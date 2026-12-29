use super::*;
use std::sync::{mpsc, Arc};

const RIGHT: &str = "right";

/// A server that lets `RIGHT` in, and answers `refusal` to a connection without credentials.
#[derive(Default)]
struct Server {
    refusal: u32,
    signed_in: AtomicBool,
    opens: bool,
    /// The Credential Manager refuses what it is given.
    forgets: bool,
    connections: Mutex<Vec<(String, Option<String>)>>,
    remembered: Mutex<Vec<(String, String)>>,
}

impl Server {
    fn refusing(refusal: u32) -> Self {
        Self {
            refusal,
            ..Default::default()
        }
    }
}

impl ShareNetwork for Server {
    fn connect(&self, remote: &str, user: Option<&str>, password: Option<&str>) -> u32 {
        self.connections
            .lock()
            .unwrap()
            .push((remote.to_owned(), user.map(str::to_owned)));
        if self.signed_in.load(Ordering::Acquire) {
            return 0;
        }
        match password {
            None => self.refusal,
            Some("no-rights") => ERROR_ACCESS_DENIED.0,
            Some("taken") => ERROR_SESSION_CREDENTIAL_CONFLICT.0,
            Some(RIGHT) => {
                self.signed_in.store(true, Ordering::Release);
                0
            }
            Some(_) => ERROR_INVALID_PASSWORD.0,
        }
    }
    fn opens(&self, _folder: &str) -> bool {
        self.opens || self.signed_in.load(Ordering::Acquire)
    }
    fn remember(&self, server: &str, user: &str, _password: &str) -> std::io::Result<()> {
        if self.forgets {
            return Err(std::io::Error::from_raw_os_error(2202));
        }
        self.remembered
            .lock()
            .unwrap()
            .push((server.to_owned(), user.to_owned()));
        Ok(())
    }
}

fn login(password: &str, save: PasswordSave) -> RemoteAnswer {
    RemoteAnswer::Login {
        user: "name".into(),
        domain: String::new(),
        password: password.into(),
        save,
    }
}

/// Signs in to `path`, answering each prompt with the next of `answers`: the prompts too.
fn run(
    path: &str,
    server: &Server,
    answers: Vec<RemoteAnswer>,
) -> (Result<RemoteLocation, RemoteError>, Vec<RemotePrompt>) {
    let mut answers = answers.into_iter();
    let mut prompts = Vec::new();
    let result = sign_in(
        path,
        &mut |prompt| {
            prompts.push(prompt.clone());
            answers.next().expect("one prompt too many")
        },
        &AtomicBool::new(false),
        server,
    );
    (result, prompts)
}

fn share(server: &str, share: Option<&str>) -> Option<Share> {
    Some(Share {
        server: server.into(),
        share: share.map(str::to_owned),
    })
}

#[test]
fn servers_and_shares_are_read_from_network_paths_only() {
    assert_eq!(Share::of(r"\\nas"), share("nas", None));
    assert_eq!(Share::of(r"\\nas\"), share("nas", None));
    assert_eq!(Share::of(r"\\nas\data\a\b"), share("nas", Some("data")));
    assert_eq!(Share::of("//nas/data"), share("nas", Some("data")));
    assert_eq!(Share::of(r"\\?\UNC\nas\data"), share("nas", Some("data")));
    assert_eq!(Share::of(r"\\?\unc\nas"), share("nas", None));
    assert_eq!(
        Share::of(r"\\192.168.1.2\data"),
        share("192.168.1.2", Some("data"))
    );
    for local in [
        r"C:\data",
        r"\\?\C:\data",
        r"\\?\Volume{0}\",
        r"\\.\PhysicalDrive0",
        r"\\wsl$\Ubuntu",
        r"\\WSL.localhost\Ubuntu\home",
        r"\\",
        "mtp://Phone/DCIM",
    ] {
        assert_eq!(Share::of(local), None, "{local}");
    }
    assert_eq!(Share::of(r"\\nas").unwrap().remote(), r"\\nas\IPC$");
    assert_eq!(Share::of(r"\\nas\data\x").unwrap().remote(), r"\\nas\data");
    assert!(Share::of(r"\\host@SSL\DavWWWRoot").unwrap().is_webdav());
    assert!(!Share::of(r"\\nas\data").unwrap().is_webdav());
}

#[test]
fn only_refusals_of_a_server_may_be_lifted_by_signing_in() {
    let now = Duration::ZERO;
    for code in [5, 86, 1219, 1272, 1312, 1326, 1327, 1330, 1331, 1907, 1909] {
        assert!(may_help(r"\\nas\data", Some(code), now), "{code}");
    }
    for code in [2, 3, 32, 53, 64, 67, 121] {
        assert!(!may_help(r"\\nas\data", Some(code), now), "{code}");
    }
    assert!(!may_help(r"\\nas\data", None, now));
    assert!(!may_help(r"C:\data", Some(1326), now));
    assert!(!may_help(r"\\wsl$\Ubuntu", Some(5), now));
    // A share list that fails at once may be a refusal; a silent server takes its time.
    assert!(may_help(r"\\nas", Some(1203), now));
    assert!(!may_help(r"\\nas", Some(1203), Duration::from_secs(21)));
    assert!(!may_help(r"\\nas\data", Some(1203), now));
}

#[test]
fn a_wrong_password_asks_again_with_the_reason() {
    let server = Server::refusing(ERROR_LOGON_FAILURE.0);
    let (result, prompts) = run(
        r"\\retry\data\folder",
        &server,
        vec![
            login("wrong", PasswordSave::Permanently),
            login(RIGHT, PasswordSave::Permanently),
        ],
    );
    assert_eq!(
        result,
        Ok(RemoteLocation::Local(r"\\retry\data\folder".into()))
    );
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[0].system_dialog, Some(0));
    assert_eq!(prompts[0].message, "retry");
    assert!(prompts[0].saving && !prompts[0].retry && prompts[0].user.is_empty());
    assert_eq!(prompts[1].system_dialog, Some(ERROR_INVALID_PASSWORD.0));
    assert!(prompts[1].retry);
    assert_eq!(prompts[1].user, "name");
    // Only what connected is kept.
    assert_eq!(
        *server.remembered.lock().unwrap(),
        [("retry".to_owned(), "name".to_owned())]
    );
    assert_eq!(server.connections.lock().unwrap()[0].0, r"\\retry\data");
}

#[test]
fn a_server_alone_signs_in_to_its_ipc_share_and_keeps_nothing_unasked() {
    let server = Server::refusing(GUEST_BLOCKED);
    let (result, prompts) = run(r"\\ipc", &server, vec![login(RIGHT, PasswordSave::Never)]);
    assert_eq!(result, Ok(RemoteLocation::Local(r"\\ipc".into())));
    // A restriction is worded from the first dialog.
    assert_eq!(prompts[0].system_dialog, Some(GUEST_BLOCKED));
    assert_eq!(server.connections.lock().unwrap()[0].0, r"\\ipc\IPC$");
    assert!(server.remembered.lock().unwrap().is_empty());
}

#[test]
fn an_account_refused_for_the_share_may_be_changed() {
    struct Forbidding(Server);
    impl ShareNetwork for Forbidding {
        fn connect(&self, remote: &str, user: Option<&str>, password: Option<&str>) -> u32 {
            match password {
                Some("other") => ERROR_ACCESS_DENIED.0,
                _ => self.0.connect(remote, user, password),
            }
        }
        fn opens(&self, _folder: &str) -> bool {
            false
        }
        fn remember(&self, _: &str, _: &str, _: &str) -> std::io::Result<()> {
            Ok(())
        }
    }
    let server = Forbidding(Server::refusing(ERROR_INVALID_PASSWORD.0));
    let mut shown = Vec::new();
    let mut answers = vec![
        login("other", PasswordSave::Never),
        login(RIGHT, PasswordSave::Never),
    ]
    .into_iter();
    let result = sign_in(
        r"\\forbidding\data",
        &mut |prompt| {
            shown.push(prompt.system_dialog);
            answers.next().unwrap()
        },
        &AtomicBool::new(false),
        &server,
    );
    assert!(result.is_ok());
    assert_eq!(shown, [Some(0), Some(ERROR_ACCESS_DENIED.0)]);
}

#[test]
fn a_refusal_a_password_cannot_change_asks_nothing() {
    // A folder refused inside a share that answers: listing again shows the refusal.
    let mut server = Server::refusing(ERROR_ACCESS_DENIED.0);
    server.opens = true;
    let (result, prompts) = run(r"\\valid\data\private", &server, Vec::new());
    assert!(result.is_ok() && prompts.is_empty());
    assert!(server.connections.lock().unwrap().is_empty());
    // A server gone, or a share list refused to the account of the session.
    for (path, code) in [
        (r"\\refused\data", 53),
        (r"\\refused\data", 67),
        (r"\\refused", ERROR_ACCESS_DENIED.0),
    ] {
        let server = Server::refusing(code);
        let (result, prompts) = run(path, &server, Vec::new());
        assert_eq!(result, Err(RemoteError::NotNeeded), "{code}");
        assert!(prompts.is_empty());
    }
    assert_eq!(
        run(r"C:\data", &Server::default(), Vec::new()).0,
        Err(RemoteError::Unsupported)
    );
}

#[test]
fn a_share_denied_to_the_session_asks_once() {
    let denied = ERROR_ACCESS_DENIED.0;
    let ask = |answers: Vec<RemoteAnswer>| {
        let server = Server::refusing(denied);
        run(r"\\denied\data", &server, answers)
    };
    let typed = |password| login(password, PasswordSave::Never);

    let (result, prompts) = ask(vec![typed(RIGHT)]);
    assert!(result.is_ok());
    assert_eq!(prompts[0].system_dialog, Some(denied));
    // Denied again: the refusal of the listing, without a second dialog.
    let (result, prompts) = ask(vec![typed("no-rights")]);
    assert_eq!(result, Err(RemoteError::NotNeeded));
    assert_eq!(prompts.len(), 1);
    // A wrong password still asks again, and is denied only once right.
    let (result, prompts) = ask(vec![typed("wrong"), typed("no-rights")]);
    assert_eq!(result, Err(RemoteError::NotNeeded));
    assert_eq!(prompts[1].system_dialog, Some(ERROR_INVALID_PASSWORD.0));
    // Windows does not mix two accounts on one server.
    let (result, _) = ask(vec![typed("taken")]);
    assert_eq!(
        result,
        Err(RemoteError::CredentialConflict("denied".into()))
    );
    let server = Server::refusing(denied);
    let (result, _) = run(r"\\denied-left\data", &server, vec![RemoteAnswer::Cancel]);
    assert_eq!(result, Err(RemoteError::Cancelled));
}

/// A server during whose answer to connection `at` the tab leaves.
struct Leaving<'a> {
    server: Server,
    cancel: &'a AtomicBool,
    at: usize,
}

impl ShareNetwork for Leaving<'_> {
    fn connect(&self, remote: &str, user: Option<&str>, password: Option<&str>) -> u32 {
        let code = self.server.connect(remote, user, password);
        if self.server.connections.lock().unwrap().len() == self.at {
            self.cancel.store(true, Ordering::Release);
        }
        code
    }
    fn opens(&self, folder: &str) -> bool {
        self.server.opens(folder)
    }
    fn remember(&self, server: &str, user: &str, password: &str) -> std::io::Result<()> {
        self.server.remember(server, user, password)
    }
}

#[test]
fn no_dialog_opens_for_a_place_left_while_the_server_is_asked() {
    // During the probe before the first dialog, then while a wrong password is checked.
    for (at, dialogs) in [(2, 0), (3, 1)] {
        let cancel = AtomicBool::new(false);
        let network = Leaving {
            server: Server::refusing(ERROR_LOGON_FAILURE.0),
            cancel: &cancel,
            at,
        };
        let mut shown = 0;
        let result = sign_in(
            r"\\leaving\data",
            &mut |_| {
                shown += 1;
                login("wrong", PasswordSave::Never)
            },
            &cancel,
            &network,
        );
        assert_eq!(result, Err(RemoteError::Cancelled), "{at}");
        assert_eq!(shown, dialogs, "{at}");
    }
}

#[test]
fn a_local_account_is_kept_under_the_name_of_its_server() {
    let answer = |user: &str| RemoteAnswer::Login {
        user: user.into(),
        domain: String::new(),
        password: RIGHT.into(),
        save: PasswordSave::Permanently,
    };
    for (typed, kept) in [(r".\bob", r"named\bob"), (r"office\bob", r"office\bob")] {
        let server = Server::refusing(ERROR_LOGON_FAILURE.0);
        let (result, _) = run(r"\\named\data", &server, vec![answer(typed)]);
        assert!(result.is_ok());
        assert_eq!(server.remembered.lock().unwrap()[0].1, kept);
    }
}

#[test]
fn a_password_that_cannot_be_kept_is_reported() {
    let server = Server {
        forgets: true,
        ..Server::refusing(ERROR_LOGON_FAILURE.0)
    };
    let (result, _) = run(
        r"\\forgetful\data",
        &server,
        vec![login(RIGHT, PasswordSave::Permanently)],
    );
    assert!(
        matches!(&result, Ok(RemoteLocation::Unremembered { path, reason })
            if path.as_os_str() == r"\\forgetful\data" && !reason.is_empty()),
        "{result:?}"
    );
}

#[test]
fn another_account_already_connected_is_said() {
    let server = Server::refusing(ERROR_SESSION_CREDENTIAL_CONFLICT.0);
    let (result, prompts) = run(r"\\taken\data", &server, Vec::new());
    assert_eq!(result, Err(RemoteError::CredentialConflict("taken".into())));
    assert!(prompts.is_empty());
}

#[test]
fn a_dismissed_dialog_cancels_and_connects_nothing() {
    let server = Server::refusing(ERROR_LOGON_FAILURE.0);
    let (result, prompts) = run(r"\\dismissed\data", &server, vec![RemoteAnswer::Cancel]);
    assert_eq!(result, Err(RemoteError::Cancelled));
    assert_eq!(prompts.len(), 1);
    assert!(server
        .connections
        .lock()
        .unwrap()
        .iter()
        .all(|(_, user)| user.is_none()));
    // Asked anew the next time the server is opened.
    let (result, _) = run(
        r"\\dismissed\data",
        &server,
        vec![login(RIGHT, PasswordSave::Never)],
    );
    assert!(result.is_ok());
}

#[test]
fn what_is_typed_for_a_tab_that_left_is_dropped() {
    let server = Server::refusing(ERROR_LOGON_FAILURE.0);
    let cancel = AtomicBool::new(false);
    let result = sign_in(
        r"\\left\data",
        &mut |_| {
            cancel.store(true, Ordering::Release);
            login(RIGHT, PasswordSave::Permanently)
        },
        &cancel,
        &server,
    );
    assert_eq!(result, Err(RemoteError::Cancelled));
    assert!(!server.signed_in.load(Ordering::Acquire));
    assert!(server.remembered.lock().unwrap().is_empty());
}

/// Two tabs on one server: the second waits for the dialog of the first, then follows it.
fn two_tabs(name: &str, answer: RemoteAnswer) -> Result<RemoteLocation, RemoteError> {
    let server = Arc::new(Server::refusing(ERROR_LOGON_FAILURE.0));
    let (shown, wait_shown) = mpsc::channel();
    let (answered, wait_answer) = mpsc::channel::<RemoteAnswer>();
    let first = {
        let server = server.clone();
        let path = format!(r"\\{name}\data");
        std::thread::spawn(move || {
            sign_in(
                &path,
                &mut |_| {
                    shown.send(()).unwrap();
                    wait_answer.recv().unwrap()
                },
                &AtomicBool::new(false),
                &*server,
            )
        })
    };
    wait_shown.recv().unwrap();
    let second = {
        let server = server.clone();
        let path = format!(r"\\{name}\other");
        std::thread::spawn(move || {
            sign_in(
                &path,
                &mut |_| panic!("a second dialog"),
                &AtomicBool::new(false),
                &*server,
            )
        })
    };
    // The second has met its refusal and waits for its turn.
    while server.connections.lock().unwrap().len() < 3 {
        std::thread::sleep(Duration::from_millis(5));
    }
    answered.send(answer).unwrap();
    let _ = first.join().unwrap();
    second.join().unwrap()
}

#[test]
fn tabs_on_the_same_server_ask_once() {
    assert!(two_tabs("together", login(RIGHT, PasswordSave::Never)).is_ok());
    assert_eq!(
        two_tabs("together-dismissed", RemoteAnswer::Cancel),
        Err(RemoteError::Cancelled)
    );
}

/// Against a real server that asks for a password and that Windows has no session with:
/// `OXYDE_SMB_SHARE` (`\\server\share`), `OXYDE_SMB_USER` and `OXYDE_SMB_PASSWORD`. The
/// dialog is answered by the test, first wrongly; the connection made is removed.
#[test]
#[ignore = "needs a server that asks for a password"]
fn a_real_server_asks_again_after_a_wrong_password_then_lists() {
    use windows::core::HSTRING;
    use windows::Win32::NetworkManagement::WNet::{WNetCancelConnection2W, NET_CONNECT_FLAGS};
    let path = std::env::var("OXYDE_SMB_SHARE").unwrap();
    let user = std::env::var("OXYDE_SMB_USER").unwrap();
    let password = std::env::var("OXYDE_SMB_PASSWORD").unwrap();
    let refused = std::fs::read_dir(&path).map(|_| ()).unwrap_err();
    assert!(
        may_help(&path, refused.raw_os_error(), Duration::ZERO),
        "{refused}"
    );
    let mut reasons = Vec::new();
    let mut answers = [format!("{password}-wrong"), password].into_iter();
    let result = sign_in(
        &path,
        &mut |prompt| {
            reasons.push(prompt.system_dialog);
            RemoteAnswer::Login {
                user: user.clone(),
                domain: String::new(),
                password: answers.next().expect("asked a third time"),
                save: PasswordSave::Never,
            }
        },
        &AtomicBool::new(false),
        &super::super::windows_credential_dialog::Network,
    );
    let listed = std::fs::read_dir(&path).map(|entries| entries.count());
    let remote = HSTRING::from(Share::of(&path).unwrap().remote());
    let removed = unsafe { WNetCancelConnection2W(&remote, NET_CONNECT_FLAGS(0), true) };
    println!("{refused}; reasons {reasons:?}; listed {listed:?}; removed {removed:?}");
    assert_eq!(result, Ok(RemoteLocation::Local(path.into())));
    assert_eq!(reasons, [Some(0), Some(ERROR_INVALID_PASSWORD.0)]);
    assert!(listed.unwrap() > 0);
}
