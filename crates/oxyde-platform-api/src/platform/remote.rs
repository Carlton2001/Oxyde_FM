//! Remote locations that ask for credentials. Linux reaches them by URI, such as
//! `smb://server/share`, mounts them through GVfs, as Nautilus does, and browses them at their
//! local FUSE path. Windows signs in to the server of a `\\server\share` path that refused
//! to be listed, as Explorer does.

/// What the server asks before mounting; `retry` follows a refused answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemotePrompt {
    pub message: String,
    pub user: String,
    pub domain: String,
    pub needs_user: bool,
    pub needs_domain: bool,
    pub needs_password: bool,
    pub anonymous: bool,
    pub saving: bool,
    pub retry: bool,
    /// A question rather than credentials: the answers offered, in order.
    pub choices: Vec<String>,
    /// Windows: asked with the system's credential dialog, which words this error code (0 for
    /// none), `message` naming the server. None where Oxyde draws its own dialog.
    pub system_dialog: Option<u32>,
}

/// How long the password outlives the mount, as GNOME's mount dialog offers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PasswordSave {
    /// Forgotten once the share is unmounted.
    #[default]
    Never,
    /// Kept until the user logs out.
    Session,
    /// Kept in the user's keyring.
    Permanently,
}

#[derive(Clone, PartialEq, Eq)]
pub enum RemoteAnswer {
    Login {
        user: String,
        domain: String,
        password: String,
        save: PasswordSave,
    },
    Anonymous,
    /// The index of the chosen answer to a question.
    Choice(usize),
    Cancel,
}

/// Never prints the credentials, should an answer reach a log or a panic message.
impl std::fmt::Debug for RemoteAnswer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Login { save, .. } => formatter
                .debug_struct("Login")
                .field("save", save)
                .finish_non_exhaustive(),
            Self::Anonymous => formatter.write_str("Anonymous"),
            Self::Choice(index) => formatter.debug_tuple("Choice").field(index).finish(),
            Self::Cancel => formatter.write_str("Cancel"),
        }
    }
}

/// Where a connected location is browsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteLocation {
    /// A folder of the mounted share, at its local path.
    Local(std::path::PathBuf),
    /// A server or network list, enumerated by URI.
    Browse(String),
    /// As `Local`, for a password that was to be remembered and could not be, and why.
    Unremembered {
        path: std::path::PathBuf,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteError {
    Unsupported,
    /// The user dismissed the credentials prompt: nothing to report.
    Cancelled,
    /// Signing in would change nothing: the refusal of the listing stands.
    NotNeeded,
    /// Windows is connected to this server under another user name, which it does not mix.
    CredentialConflict(String),
    Other(String),
}

impl std::fmt::Display for RemoteError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => formatter.write_str("Remote locations are unavailable"),
            Self::Cancelled => formatter.write_str("Cancelled"),
            Self::NotNeeded => formatter.write_str("No sign-in needed"),
            Self::CredentialConflict(server) => {
                write!(
                    formatter,
                    "Already connected to {server} with another user name"
                )
            }
            Self::Other(detail) => formatter.write_str(detail),
        }
    }
}
