use std::path::PathBuf;
pub struct ShellNewTemplate {
    pub label: String,
    pub extension: String,
    /// Name Windows gives the new file, without its extension (`ItemName`).
    pub item_name: Option<String>,
    pub contents: Contents,
}

pub enum Contents {
    Empty,
    File(PathBuf),
    RegistryData(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellNewCommand {
    pub label: String,
    pub verb: Option<String>,
    /// Rank among the commands sharing this label and verb, so that each stays reachable.
    pub occurrence: usize,
}

pub struct ShellNewEntry<I> {
    pub command: ShellNewCommand,
    pub extension: Option<String>,
    /// Native BGRA pixels, when Windows publishes a bitmap for the command.
    pub icon: Option<I>,
    /// Windows hands the new file to a program or a wizard, such as the shortcut's,
    /// which may still rename or delete it: Oxyde must not rename it as well.
    pub runs_program: bool,
}
