//! A folder that refuses the user, owner included: one they merely denied to themselves can be
//! opened again by them. The handle that sets its rights is taken before.
use std::fs::File;
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::{LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    SetKernelObjectSecurity, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
};

/// Read and listed only; `OW` keeps from the owner the rights Windows gives them unasked.
pub(crate) const CLOSED: &str = "0x1200a9";
/// `CLOSED`, and the attributes can be written.
#[allow(dead_code)]
pub(crate) const ATTRIBUTES: &str = "0x1201a9";
pub(crate) const OPEN: &str = "FA";

pub(crate) struct ClosedFolder(File);

impl ClosedFolder {
    /// `path`, a folder of the user, closed until `set` opens it again.
    pub(crate) fn new(path: &Path) -> Self {
        const READ_CONTROL_WRITE_DAC: u32 = 0x0002_0000 | 0x0004_0000;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let folder = Self(
            std::fs::OpenOptions::new()
                .access_mode(READ_CONTROL_WRITE_DAC)
                .share_mode(7)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
                .unwrap(),
        );
        folder.set(CLOSED);
        folder
    }

    /// Gives `rights` on the folder itself. What is created in it can be filled, but neither
    /// renamed nor removed while the folder is closed.
    pub(crate) fn set(&self, rights: &str) {
        let items = "0x1200ef";
        let text = format!(
            "D:P(A;;{rights};;;WD)(A;;{rights};;;OW)(A;OICIIO;{items};;;WD)(A;OICIIO;{items};;;OW)"
        );
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the descriptor is allocated by the first call and freed by the last.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(text),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .unwrap();
            let set = SetKernelObjectSecurity(
                HANDLE(self.0.as_raw_handle()),
                DACL_SECURITY_INFORMATION,
                descriptor,
            );
            LocalFree(Some(HLOCAL(descriptor.0)));
            // Removed meanwhile, it has no rights any more.
            if self.0.metadata().is_ok() {
                set.unwrap();
            }
        }
    }
}

impl Drop for ClosedFolder {
    fn drop(&mut self) {
        self.set(OPEN);
    }
}
