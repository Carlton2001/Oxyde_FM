#[path = "../oxyde-integration-tests/tests/support/windows_reparse.rs"]
mod fixtures;
pub(crate) use fixtures::Retarget;

pub(crate) fn junction(link: &std::path::Path, target: &std::path::Path) {
    let shell = super::platform()
        .system_executable(super::SystemExecutable::PowerShell)
        .unwrap();
    fixtures::junction(&shell, link, target);
}
