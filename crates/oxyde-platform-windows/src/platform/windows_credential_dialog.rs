//! What `windows_share_login` asks of Windows: the credential dialog that Explorer shows, a
//! connection without a drive letter, and the Credential Manager.

use super::windows_com::ComApartment;
use super::windows_share_login::ShareNetwork;
use super::{PasswordSave, RemoteAnswer, RemotePrompt};
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::NetworkManagement::WNet::{
    WNetAddConnection2W, CONNECT_TEMPORARY, NETRESOURCEW, RESOURCETYPE_ANY,
};
use windows::Win32::Security::Credentials::{
    CredPackAuthenticationBufferW, CredUIPromptForWindowsCredentialsW,
    CredUnPackAuthenticationBufferW, CredWriteW, CREDENTIALW, CREDUIWIN_CHECKBOX,
    CREDUIWIN_GENERIC, CREDUI_INFOW, CRED_PACK_FLAGS, CRED_PACK_GENERIC_CREDENTIALS,
    CRED_PERSIST_ENTERPRISE, CRED_TYPE_DOMAIN_PASSWORD,
};
use windows::Win32::System::Com::CoTaskMemFree;
use zeroize::{Zeroize, Zeroizing};

/// Room for a name with its domain, and for a password, as the dialog limits them.
const TEXT: usize = 514;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `text` cut to what a field of `limit` characters, its end included, holds.
fn fitting(text: &str, limit: usize) -> Vec<u16> {
    let mut wide: Vec<u16> = text.encode_utf16().take(limit - 1).collect();
    wide.push(0);
    wide
}

fn read(text: &[u16]) -> String {
    let end = text.iter().position(|unit| *unit == 0);
    String::from_utf16_lossy(&text[..end.unwrap_or(text.len())])
}

/// A password read into one allocation, so that no copy of it stays behind.
fn read_secret(text: &[u16]) -> String {
    let end = text.iter().position(|unit| *unit == 0);
    let text = &text[..end.unwrap_or(text.len())];
    // Three bytes of UTF-8 at most for each unit of UTF-16.
    let mut secret = String::with_capacity(text.len() * 3);
    secret.extend(
        char::decode_utf16(text.iter().copied())
            .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER)),
    );
    secret
}

/// Explorer's dialog over `owner`, with the reason of `prompt` and "Remember my credentials".
/// Blocking, on a thread of its own.
pub(super) fn ask(
    prompt: &RemotePrompt,
    title: &str,
    message: &str,
    owner: Option<u64>,
) -> RemoteAnswer {
    let Some(error) = prompt.system_dialog else {
        return RemoteAnswer::Cancel;
    };
    let owner = HWND(owner.unwrap_or_default() as usize as *mut std::ffi::c_void);
    let _com = match ComApartment::sta_or_existing() {
        Ok(com) => com,
        Err(error) => {
            log::warn!("Cannot show the credential dialog: {error}");
            return RemoteAnswer::Cancel;
        }
    };
    let title = fitting(title, 128);
    let message = fitting(message, 1024);
    let info = CREDUI_INFOW {
        cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
        hwndParent: owner,
        pszMessageText: PCWSTR(message.as_ptr()),
        pszCaptionText: PCWSTR(title.as_ptr()),
        hbmBanner: Default::default(),
    };
    // The name typed before comes back, with an empty password.
    let typed = packed_name(&prompt.user);
    let mut package = 0;
    let mut answer = std::ptr::null_mut();
    let mut size = 0;
    let mut save = BOOL(0);
    let flags = if prompt.saving {
        CREDUIWIN_GENERIC | CREDUIWIN_CHECKBOX
    } else {
        CREDUIWIN_GENERIC
    };
    // SAFETY: the texts and the packed name outlive the call, which fills `answer` with a
    // buffer of `size` bytes freed below.
    let status = unsafe {
        CredUIPromptForWindowsCredentialsW(
            Some(&info),
            error,
            &mut package,
            typed.as_ref().map(|buffer| buffer.as_ptr().cast()),
            typed.as_ref().map_or(0, |buffer| buffer.len() as u32),
            &mut answer,
            &mut size,
            prompt.saving.then_some(&mut save as *mut BOOL),
            flags,
        )
    };
    if status != 0 {
        if status != ERROR_CANCELLED.0 {
            log::warn!("The credential dialog failed with error {status}");
        }
        return RemoteAnswer::Cancel;
    }
    let mut user = [0u16; TEXT];
    let mut domain = [0u16; TEXT];
    let mut password = Zeroizing::new([0u16; TEXT]);
    let (mut user_length, mut domain_length, mut password_length) =
        (TEXT as u32, TEXT as u32, TEXT as u32);
    // SAFETY: `answer` holds `size` bytes, and each text its announced length. The buffer,
    // which holds the password, is cleared before it is freed.
    let unpacked = unsafe {
        let unpacked = CredUnPackAuthenticationBufferW(
            CRED_PACK_FLAGS(0),
            answer,
            size,
            Some(PWSTR(user.as_mut_ptr())),
            &mut user_length,
            Some(PWSTR(domain.as_mut_ptr())),
            Some(&mut domain_length),
            Some(PWSTR(password.as_mut_ptr())),
            &mut password_length,
        );
        std::slice::from_raw_parts_mut(answer.cast::<u8>(), size as usize).zeroize();
        CoTaskMemFree(Some(answer));
        unpacked
    };
    if let Err(error) = unpacked {
        log::warn!("Cannot read the credential dialog's answer: {error}");
        return RemoteAnswer::Cancel;
    }
    let (user, domain) = (read(&user), read(&domain));
    RemoteAnswer::Login {
        user: if domain.is_empty() {
            user.trim().to_owned()
        } else {
            format!(r"{domain}\{}", user.trim())
        },
        domain: String::new(),
        password: read_secret(password.as_slice()),
        save: if save.as_bool() {
            PasswordSave::Permanently
        } else {
            PasswordSave::Never
        },
    }
}

/// `user` as the dialog takes a name to show.
fn packed_name(user: &str) -> Option<Vec<u8>> {
    if user.is_empty() {
        return None;
    }
    let user = wide(user);
    let mut size = 0;
    // SAFETY: the first call measures, the second fills a buffer of that size.
    unsafe {
        let _ = CredPackAuthenticationBufferW(
            CRED_PACK_GENERIC_CREDENTIALS,
            PCWSTR(user.as_ptr()),
            windows::core::w!(""),
            None,
            &mut size,
        );
        let mut buffer = vec![0u8; size as usize];
        CredPackAuthenticationBufferW(
            CRED_PACK_GENERIC_CREDENTIALS,
            PCWSTR(user.as_ptr()),
            windows::core::w!(""),
            Some(buffer.as_mut_ptr()),
            &mut size,
        )
        .ok()?;
        buffer.truncate(size as usize);
        Some(buffer)
    }
}

pub(super) struct Network;

impl ShareNetwork for Network {
    fn connect(&self, remote: &str, user: Option<&str>, password: Option<&str>) -> u32 {
        let mut remote = wide(remote);
        let user = user.map(wide);
        // A UTF-16 text has no more units than its UTF-8 has bytes: one allocation.
        let password = password.map(|password| {
            let mut wide = Zeroizing::new(Vec::with_capacity(password.len() + 1));
            wide.extend(password.encode_utf16().chain(std::iter::once(0)));
            wide
        });
        let resource = NETRESOURCEW {
            dwType: RESOURCETYPE_ANY,
            lpRemoteName: PWSTR(remote.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: the resource and the texts outlive the call; a null pointer asks for the
        // session's or the saved credentials.
        unsafe {
            WNetAddConnection2W(
                &resource,
                password
                    .as_ref()
                    .map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr())),
                user.as_ref()
                    .map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr())),
                CONNECT_TEMPORARY,
            )
            .0
        }
    }

    fn opens(&self, folder: &str) -> bool {
        std::fs::metadata(folder).is_ok()
    }

    /// As Explorer saves them: a Windows credential of the server, which the system presents
    /// by itself from then on. One already kept for this server is replaced.
    fn remember(&self, server: &str, user: &str, password: &str) -> std::io::Result<()> {
        let mut target = wide(server);
        let mut user = wide(user);
        let mut secret: Zeroizing<Vec<u8>> = Zeroizing::new(Vec::with_capacity(password.len() * 2));
        for unit in password.encode_utf16() {
            secret.extend_from_slice(&unit.to_le_bytes());
        }
        let credential = CREDENTIALW {
            Type: CRED_TYPE_DOMAIN_PASSWORD,
            TargetName: PWSTR(target.as_mut_ptr()),
            UserName: PWSTR(user.as_mut_ptr()),
            CredentialBlobSize: secret.len() as u32,
            CredentialBlob: secret.as_mut_ptr(),
            Persist: CRED_PERSIST_ENTERPRISE,
            ..Default::default()
        };
        // SAFETY: the texts and the secret outlive the call, which copies them.
        unsafe { CredWriteW(&credential, 0) }.map_err(std::io::Error::other)
    }
}
