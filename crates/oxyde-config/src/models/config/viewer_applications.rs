//! The applications Space may open items in: the quick previewers found installed, which
//! come and go with them, then those the user added, and the one chosen among them, so
//! switching back to an application does not mean adding it again.
use super::AppConfig;

impl AppConfig {
    /// The applications the user added, in the order added, but those found `installed`,
    /// which are offered as such.
    pub fn added_viewer_applications(&self, installed: &[String]) -> Vec<String> {
        self.viewer_applications
            .iter()
            .filter(|added| !installed.iter().any(|found| same_application(found, added)))
            .cloned()
            .collect()
    }

    /// Whether `application` is the one Space opens items in.
    pub fn is_viewer_application(&self, application: &str) -> bool {
        self.viewer_application
            .as_deref()
            .is_some_and(|chosen| same_application(chosen, application))
    }

    /// Gives Space to `application`, added to the list unless it is there already or
    /// found `installed`.
    pub fn add_viewer_application(&mut self, application: String, installed: &[String]) {
        let known = installed
            .iter()
            .chain(&self.viewer_applications)
            .find(|known| same_application(known, &application))
            .cloned();
        let chosen = known.unwrap_or_else(|| {
            self.viewer_applications.push(application.clone());
            application
        });
        self.viewer_application = Some(chosen);
    }

    /// Takes `application` out of the list; Space goes back to the Viewer if it had it.
    pub fn remove_viewer_application(&mut self, application: &str) {
        self.viewer_applications
            .retain(|known| !same_application(known, application));
        if self.is_viewer_application(application) {
            self.viewer_application = None;
        }
    }

    /// Follows the previewers found `installed`: one added by hand is now offered as
    /// found, so it leaves with its uninstallation, and a choice neither found, added
    /// nor `chosen_exists` any more gives Space back to the Viewer. True when it changed.
    pub fn follow_installed_viewer_applications(
        &mut self,
        installed: &[String],
        chosen_exists: bool,
    ) -> bool {
        let added = self.added_viewer_applications(installed);
        let mut changed = added.len() != self.viewer_applications.len();
        self.viewer_applications = added;
        let vanished = self.viewer_application.as_deref().is_some_and(|chosen| {
            !chosen_exists
                && !installed
                    .iter()
                    .chain(&self.viewer_applications)
                    .any(|known| same_application(known, chosen))
        });
        if vanished {
            self.viewer_application = None;
            changed = true;
        }
        changed
    }
}

/// The name an application is shown by: its program's, without the extension, unless
/// the program is named after the suite it ships with.
pub fn viewer_application_name(application: &str) -> String {
    let path = oxyde_core::utils::path_text::decode(application);
    let name = path
        .file_stem()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned();
    match name.to_lowercase().as_str() {
        "powertoys.peek.ui" => "PowerToys Peek".into(),
        _ => name,
    }
}

/// Windows paths ignore case and accept either separator.
fn same_application(left: &str, right: &str) -> bool {
    if cfg!(windows) {
        let normal = |path: &str| path.replace('/', "\\").to_lowercase();
        normal(left) == normal(right)
    } else {
        left == right
    }
}

#[cfg(test)]
#[path = "tests/viewer_applications.rs"]
mod tests;
