//! Signing in to a server that refuses the current session when a tab lists `\\server` or
//! `\\server\share`, as Explorer does: the system's credential dialog, then a connection
//! without a drive letter, which Windows keeps until logoff. Oxyde stores nothing: "Remember
//! my credentials" puts them in the Windows Credential Manager.

use super::{PasswordSave, RemoteAnswer, RemoteError, RemoteLocation, RemotePrompt};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ACCOUNT_DISABLED, ERROR_ACCOUNT_EXPIRED, ERROR_ACCOUNT_LOCKED_OUT,
    ERROR_ACCOUNT_RESTRICTION, ERROR_BAD_USERNAME, ERROR_INVALID_LOGON_HOURS,
    ERROR_INVALID_PASSWORD, ERROR_INVALID_WORKSTATION, ERROR_LOGON_FAILURE,
    ERROR_LOGON_TYPE_NOT_GRANTED, ERROR_NOT_AUTHENTICATED, ERROR_NO_NET_OR_BAD_PATH,
    ERROR_NO_SUCH_LOGON_SESSION, ERROR_PASSWORD_EXPIRED, ERROR_PASSWORD_MUST_CHANGE,
    ERROR_SESSION_CREDENTIAL_CONFLICT,
};

/// Windows refuses to sign in to a server as an anonymous guest.
const GUEST_BLOCKED: u32 = 1272;
/// A server that is not there takes about 20 s to say so; one that refuses answers at once.
const PROMPT_REFUSAL: Duration = Duration::from_secs(10);

/// The calls to the system.
pub(super) trait ShareNetwork {
    /// Connects to `remote` without a drive letter, with the session's or the saved
    /// credentials when none are given: the system's error code, 0 once connected.
    fn connect(&self, remote: &str, user: Option<&str>, password: Option<&str>) -> u32;
    /// Whether the folder answers with the current session.
    fn opens(&self, folder: &str) -> bool;
    /// Keeps the credentials of `server` in the Windows Credential Manager.
    fn remember(&self, server: &str, user: &str, password: &str) -> std::io::Result<()>;
}

/// The server, and share when one is named, of a network path that may ask to sign in.
#[derive(Debug, PartialEq, Eq)]
struct Share {
    server: String,
    share: Option<String>,
}

impl Share {
    /// None for what takes no credentials of a server: local paths, devices, and the WSL
    /// distributions.
    fn of(path: &str) -> Option<Self> {
        let path = path.replace('/', "\\");
        let tail = path.strip_prefix(r"\\")?;
        let tail = match tail.strip_prefix(r"?\") {
            Some(long) if long.get(..4)?.eq_ignore_ascii_case(r"UNC\") => &long[4..],
            Some(_) => return None,
            None => tail,
        };
        let mut parts = tail.split('\\').filter(|part| !part.is_empty());
        let server = parts.next()?;
        if ["?", ".", "wsl$", "wsl.localhost"]
            .iter()
            .any(|local| server.eq_ignore_ascii_case(local))
        {
            return None;
        }
        Some(Self {
            server: server.to_owned(),
            share: parts.next().map(str::to_owned),
        })
    }

    /// `\\server\share\`, which answers once the share does.
    fn root(&self) -> Option<String> {
        self.share
            .as_ref()
            .map(|share| format!(r"\\{}\{share}\", self.server))
    }

    /// What to connect to: the share, or for a server's share list its IPC$.
    fn remote(&self) -> String {
        let share = self.share.as_deref().unwrap_or("IPC$");
        format!(r"\\{}\{share}", self.server)
    }

    /// The WebClient service keeps its own credentials: none are saved for it.
    fn is_webdav(&self) -> bool {
        self.server.contains('@')
            || self
                .share
                .as_deref()
                .is_some_and(|share| share.eq_ignore_ascii_case("DavWWWRoot"))
    }
}

/// The refusals that other credentials may lift.
fn wants_credentials(code: u32) -> bool {
    [
        ERROR_INVALID_PASSWORD,
        ERROR_LOGON_FAILURE,
        ERROR_NO_SUCH_LOGON_SESSION,
        ERROR_NOT_AUTHENTICATED,
        ERROR_ACCOUNT_RESTRICTION,
        ERROR_ACCOUNT_DISABLED,
        ERROR_ACCOUNT_EXPIRED,
        ERROR_ACCOUNT_LOCKED_OUT,
        ERROR_INVALID_LOGON_HOURS,
        ERROR_INVALID_WORKSTATION,
        ERROR_LOGON_TYPE_NOT_GRANTED,
        ERROR_PASSWORD_EXPIRED,
        ERROR_PASSWORD_MUST_CHANGE,
    ]
    .iter()
    .any(|refusal| refusal.0 == code)
        || code == GUEST_BLOCKED
}

/// Whether signing in may lift the refusal `code`, met `after` that long while listing `path`.
/// `sign_in` then asks the server itself before asking the user.
pub(super) fn may_help(path: &str, code: Option<i32>, after: Duration) -> bool {
    let (Some(share), Some(code)) = (Share::of(path), code) else {
        return false;
    };
    let code = code as u32;
    wants_credentials(code)
        || code == ERROR_ACCESS_DENIED.0
        || code == ERROR_SESSION_CREDENTIAL_CONFLICT.0
        // How a server's share list reports some refusals, and an unknown server.
        || (code == ERROR_NO_NET_OR_BAD_PATH.0 && share.share.is_none() && after < PROMPT_REFUSAL)
}

/// Held while the dialog is up: several tabs on a server ask once, and no two dialogs stack.
static PROMPTING: Mutex<()> = Mutex::new(());
/// The servers whose dialog the user dismissed, and when.
static DISMISSED: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());

fn dismiss(server: &str) {
    let mut dismissed = DISMISSED.lock().unwrap_or_else(PoisonError::into_inner);
    dismissed.retain(|(name, _)| !name.eq_ignore_ascii_case(server));
    dismissed.push((server.to_owned(), Instant::now()));
}

fn dismissed_since(server: &str, since: Instant) -> bool {
    DISMISSED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|(name, when)| name.eq_ignore_ascii_case(server) && *when >= since)
}

/// Waits for the dialog of another connection to close, giving up with this one.
fn wait_turn(cancel: &AtomicBool) -> Result<MutexGuard<'static, ()>, RemoteError> {
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(RemoteError::Cancelled);
        }
        match PROMPTING.try_lock() {
            Ok(turn) => return Ok(turn),
            Err(TryLockError::Poisoned(poisoned)) => return Ok(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// The name Windows keeps with a credential: it refuses `.\name`, which names an account of
/// the server itself.
fn credential_user(server: &str, user: &str) -> String {
    match user.strip_prefix(r".\") {
        Some(name) => format!(r"{server}\{name}"),
        None => user.to_owned(),
    }
}

/// Signs in to the server of `path` when it asks to, so that listing `path` again succeeds.
/// Blocking.
pub(super) fn sign_in(
    path: &str,
    ask: &mut dyn FnMut(&RemotePrompt) -> RemoteAnswer,
    cancel: &AtomicBool,
    network: &dyn ShareNetwork,
) -> Result<RemoteLocation, RemoteError> {
    let share = Share::of(path).ok_or(RemoteError::Unsupported)?;
    let connected = || Ok(RemoteLocation::Local(path.into()));
    let conflict = || Err(RemoteError::CredentialConflict(share.server.clone()));
    // The share answers: only the folder asked for is refused, which no password changes,
    // or another tab signed in meanwhile. Listing again tells which.
    if share.root().is_some_and(|root| network.opens(&root)) {
        return connected();
    }
    let remote = share.remote();
    // A share itself refused to the session, not a folder of it: another account may open it.
    let denied = |code| code == ERROR_ACCESS_DENIED.0 && share.share.is_some();
    let started = Instant::now();
    match network.connect(&remote, None, None) {
        0 => return connected(),
        code if code == ERROR_SESSION_CREDENTIAL_CONFLICT.0 => return conflict(),
        code if wants_credentials(code) || denied(code) => {}
        _ => return Err(RemoteError::NotNeeded),
    }
    let _turn = wait_turn(cancel)?;
    if dismissed_since(&share.server, started) {
        return Err(RemoteError::Cancelled);
    }
    // The dialog waited for may have signed in to this server.
    let mut code = network.connect(&remote, None, None);
    let mut user = String::new();
    let mut retry = false;
    // Asked because access was denied, which is asked once, as Explorer does.
    let mut asked_for_access = false;
    loop {
        match code {
            0 => return connected(),
            code if code == ERROR_SESSION_CREDENTIAL_CONFLICT.0 => return conflict(),
            code if !retry && denied(code) => asked_for_access = true,
            code if asked_for_access && denied(code) => return Err(RemoteError::NotNeeded),
            code if wants_credentials(code) => {}
            // The account typed is refused: another one may not be.
            code if retry && (code == ERROR_ACCESS_DENIED.0 || code == ERROR_BAD_USERNAME.0) => {}
            _ if !retry => return Err(RemoteError::NotNeeded),
            code => {
                let error = std::io::Error::from_raw_os_error(code as i32);
                return Err(RemoteError::Other(error.to_string()));
            }
        }
        // The first dialog says why only when an account is restricted: that the session
        // was refused is why it shows.
        let unexplained = !retry
            && [
                ERROR_INVALID_PASSWORD,
                ERROR_LOGON_FAILURE,
                ERROR_NO_SUCH_LOGON_SESSION,
                ERROR_NOT_AUTHENTICATED,
            ]
            .iter()
            .any(|plain| plain.0 == code);
        // The tab left while the server was being asked: no dialog for a place left.
        if cancel.load(Ordering::Acquire) {
            return Err(RemoteError::Cancelled);
        }
        let answer = ask(&RemotePrompt {
            message: share.server.clone(),
            user: user.clone(),
            needs_user: true,
            needs_password: true,
            saving: !share.is_webdav(),
            retry,
            system_dialog: Some(if unexplained { 0 } else { code }),
            ..Default::default()
        });
        // Held so that it is cleared whatever happens to the answer.
        let login = match answer {
            RemoteAnswer::Login {
                user,
                password,
                save,
                ..
            } => Some((user, zeroize::Zeroizing::new(password), save)),
            _ => None,
        };
        // The tab left while the dialog was up: what was typed is dropped.
        if cancel.load(Ordering::Acquire) {
            return Err(RemoteError::Cancelled);
        }
        let Some((typed, password, save)) = login else {
            dismiss(&share.server);
            return Err(RemoteError::Cancelled);
        };
        let name = (!typed.is_empty()).then_some(typed.as_str());
        code = network.connect(&remote, name, Some(&password));
        if code == 0 && save == PasswordSave::Permanently && !share.is_webdav() {
            let name = credential_user(&share.server, &typed);
            if let Err(error) = network.remember(&share.server, &name, &password) {
                log::warn!("Cannot keep the credentials of {}: {error}", share.server);
                return Ok(RemoteLocation::Unremembered {
                    path: path.into(),
                    reason: error.to_string(),
                });
            }
        }
        user = typed;
        retry = true;
    }
}

#[cfg(test)]
#[path = "windows_share_login/tests/sign_in.rs"]
mod tests;
