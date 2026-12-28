//! Files whose content a driver gives, though they are reparse points: they lead nowhere.
use super::*;
use std::os::windows::{ffi::OsStrExt, fs::MetadataExt, io::AsRawHandle};

#[link(name = "cldapi", kind = "raw-dylib")]
unsafe extern "system" {
    fn CfRegisterSyncRoot(
        root: *const u16,
        provider: *const Provider,
        policies: *const [u32; 6],
        flags: u32,
    ) -> i32;
    fn CfUnregisterSyncRoot(root: *const u16) -> i32;
    fn CfConvertToPlaceholder(
        file: *mut std::ffi::c_void,
        identity: *const u8,
        length: u32,
        flags: u32,
        usn: *mut i64,
        overlapped: *mut std::ffi::c_void,
    ) -> i32;
}
#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn RtlSetProcessPlaceholderCompatibilityMode(mode: i8) -> i8;
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn DefineDosDeviceW(flags: u32, name: *const u16, target: *const u16) -> i32;
}

/// `DDD_NO_BROADCAST_SYSTEM`, then `DDD_REMOVE_DEFINITION` too.
const DEFINE: u32 = 8;
const REMOVE: u32 = 8 | 2;

#[repr(C)]
struct Provider {
    size: u32,
    name: *const u16,
    version: *const u16,
    root_identity: *const u8,
    root_identity_length: u32,
    file_identity: *const u8,
    file_identity_length: u32,
    id: [u8; 16],
}

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// A folder whose files the driver of cloud storage gives, all of them present here, in a
/// process Windows shows them to as they are.
struct Served {
    root: tempfile::TempDir,
    /// The folder as the root of a volume: its driver marks it too, and no path may cross it.
    volume: PathBuf,
    mode: i8,
}

impl Served {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let (name, version) = (wide("Oxyde test".as_ref()), wide("1".as_ref()));
        let provider = Provider {
            size: std::mem::size_of::<Provider>() as u32,
            name: name.as_ptr(),
            version: version.as_ptr(),
            root_identity: std::ptr::null(),
            root_identity_length: 0,
            file_identity: std::ptr::null(),
            file_identity_length: 0,
            id: *b"oxyde-test-files",
        };
        // CF_HYDRATION_POLICY_ALWAYS_FULL, CF_POPULATION_POLICY_ALWAYS_FULL, then nothing.
        let policies = [24, 3, 3, 0, 0, 0];
        let path = wide(root.path().as_os_str());
        let made = unsafe { CfRegisterSyncRoot(path.as_ptr(), &provider, &policies, 2) };
        assert!(made >= 0, "{made:#x}");
        // PHCM_EXPOSE_PLACEHOLDERS.
        let mode = unsafe { RtlSetProcessPlaceholderCompatibilityMode(2) };
        let name = "OxydeServedFiles";
        let defined =
            unsafe { DefineDosDeviceW(DEFINE, wide(name.as_ref()).as_ptr(), path.as_ptr()) };
        assert_ne!(defined, 0, "{}", std::io::Error::last_os_error());
        let volume = PathBuf::from(format!(r"\\?\{name}\"));
        Self { root, volume, mode }
    }

    fn file(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.volume.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        let file = fs::File::options().write(true).open(&path).unwrap();
        // CF_CONVERT_FLAG_MARK_IN_SYNC.
        let made = unsafe {
            CfConvertToPlaceholder(
                file.as_raw_handle(),
                b"x".as_ptr(),
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert!(made >= 0, "{made:#x}");
        drop(file);
        assert!(is_reparse_point(&path));
        path
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        let path = wide(self.root.path().as_os_str());
        let name = wide("OxydeServedFiles".as_ref());
        unsafe {
            DefineDosDeviceW(REMOVE, name.as_ptr(), std::ptr::null());
            CfUnregisterSyncRoot(path.as_ptr());
            RtlSetProcessPlaceholderCompatibilityMode(self.mode);
        }
    }
}

fn is_reparse_point(path: &Path) -> bool {
    path.symlink_metadata().unwrap().file_attributes() & 0x400 != 0
}

#[::core::prelude::v1::test]
#[ignore = "alone in its process, where Windows then shows such files as they are"]
fn native_files_that_a_driver_gives_are_files_like_any_other() {
    let served = Served::new();
    let big: Vec<u8> = (0..3_000_000u32).map(|at| (at / 7) as u8).collect();
    let folder = served.volume.join("in/folder");
    let one = served.file("in/folder/one", b"one");
    served.file("in/folder/sub/big", &big);
    let targets = tempfile::tempdir().unwrap();
    let holds = |folder: &Path| {
        assert_eq!(fs::read(folder.join("one")).unwrap(), b"one");
        assert!(fs::read(folder.join("sub/big")).unwrap() == big);
    };

    let target = targets.path().join("copy");
    fs::create_dir(&target).unwrap();
    let copy = Transfer::run(FileOpType::Copy, vec![folder.clone()], &target).completed();
    holds(&target.join("folder"));
    assert!(!is_reparse_point(&target.join("folder/one")));
    copy.undo();
    assert!(gone(&target.join("folder")));

    // One by one on the same volume, over files that a driver gives too.
    let merged = served.volume.join("merged");
    let place = served.file("merged/folder/one", b"replaced");
    let agreed = replace(&[&folder]);
    Transfer::replacing(FileOpType::Copy, vec![folder.clone()], &merged, agreed).completed();
    holds(&merged.join("folder"));
    fs::remove_dir_all(merged.join("folder/sub")).unwrap();
    fs::remove_file(&place).unwrap();
    let agreed = replace(&[&folder]);
    let sources = vec![folder.clone()];
    let transfer = Transfer::replacing(FileOpType::Move, sources, &merged, agreed).completed();
    holds(&merged.join("folder"));
    assert!(gone(&folder));
    transfer.undo();
    holds(&folder);
    transfer.redo();
    holds(&merged.join("folder"));
    transfer.undo();
    holds(&folder);

    if let Some(volume) = std::env::var_os("OXYDE_TEST_SECOND_VOLUME") {
        let target = tempfile::tempdir_in(volume).unwrap();
        let sources = vec![folder.clone()];
        let transfer = Transfer::run(FileOpType::Move, sources, target.path()).completed();
        holds(&target.path().join("folder"));
        assert!(gone(&one) && gone(&folder));
        transfer.undo();
        holds(&folder);
        assert!(gone(&target.path().join("folder")));
    }
}
