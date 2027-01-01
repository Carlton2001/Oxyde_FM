use super::*;
use std::time::{Duration, SystemTime};

fn copy_all(source: &Path, destination: &Path, held: Option<&File>) -> io::Result<Vec<u64>> {
    let mut steps = Vec::new();
    let parent = File::open(destination.parent().unwrap())?;
    copy(
        source,
        destination,
        held,
        &parent,
        &mut |_| Ok(()),
        &mut |_, _, _| {},
        &mut |copied| {
            steps.push(copied);
            Ok(())
        },
    )?;
    Ok(steps)
}

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|index| (index % 251) as u8).collect()
}

#[test]
fn the_held_descriptor_is_read_even_at_its_end_and_after_a_substitution() {
    use std::io::Read;
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::write(&source, b"verified").unwrap();
    let mut held = File::open(&source).unwrap();
    held.read_to_end(&mut Vec::new()).unwrap();
    std::fs::remove_file(&source).unwrap();
    std::fs::write(&source, b"substituted").unwrap();
    let destination = root.path().join("copy");
    copy_all(&source, &destination, Some(&held)).unwrap();
    assert_eq!(std::fs::read(&destination).unwrap(), b"verified");
}

#[test]
fn mode_and_both_dates_are_kept() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::write(&source, b"data").unwrap();
    std::fs::set_permissions(&source, Permissions::from_mode(0o4750)).unwrap();
    let accessed = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_100_000_000);
    File::options()
        .write(true)
        .open(&source)
        .unwrap()
        .set_times(
            FileTimes::new()
                .set_accessed(accessed)
                .set_modified(modified),
        )
        .unwrap();
    let destination = root.path().join("copy");
    copy_all(&source, &destination, None).unwrap();
    let copied = std::fs::metadata(&destination).unwrap();
    // The copy has the same owner here: setuid stays.
    assert_eq!(copied.mode() & 0o7777, 0o4750);
    assert_eq!(copied.modified().unwrap(), modified);
    assert_eq!(copied.accessed().unwrap(), accessed);
}

#[test]
fn set_id_bits_are_dropped_for_another_owner() {
    let Ok(foreign) = std::fs::metadata("/usr/bin/passwd") else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let own = root.path().join("own");
    std::fs::write(&own, b"").unwrap();
    let own = std::fs::metadata(&own).unwrap();
    if foreign.uid() == own.uid() {
        return;
    }
    assert_eq!(mode(&foreign, &own), foreign.mode() & 0o7777 & !SET_ID);
}

#[test]
fn a_file_larger_than_one_kernel_request_is_copied_across_volumes() {
    let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let bytes = pattern(KERNEL_CHUNK + BUFFER + 17);
    for (source, destination) in [
        (root.path().join("source"), root.path().join("copy")),
        (root.path().join("source"), other.path().join("copy")),
    ] {
        std::fs::write(&source, &bytes).unwrap();
        let steps = copy_all(&source, &destination, None).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), bytes);
        assert!(steps.windows(2).all(|pair| pair[0] <= pair[1]), "{steps:?}");
        assert_eq!(steps.last(), Some(&(bytes.len() as u64)));
        assert!(steps.len() >= 2, "{steps:?}");
    }
}

#[test]
fn a_progress_refusal_stops_the_copy() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::write(&source, pattern(BUFFER * 3)).unwrap();
    let destination = root.path().join("copy");
    let mut calls = 0;
    let parent = File::open(root.path()).unwrap();
    let error = copy(
        &source,
        &destination,
        None,
        &parent,
        &mut |_| Ok(()),
        &mut |_, _, _| {},
        &mut |_| {
            calls += 1;
            if calls > 1 {
                Err(io::ErrorKind::Interrupted.into())
            } else {
                Ok(())
            }
        },
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
}

#[test]
fn a_folder_is_refused_and_an_existing_output_is_kept() {
    let root = tempfile::tempdir().unwrap();
    let destination = root.path().join("copy");
    assert!(copy_all(root.path(), &destination, None).is_err());
    assert!(!destination.exists());
    let source = root.path().join("source");
    std::fs::write(&source, b"new").unwrap();
    std::fs::write(&destination, b"kept").unwrap();
    assert!(copy_all(&source, &destination, None).is_err());
    assert_eq!(std::fs::read(&destination).unwrap(), b"kept");
}

#[test]
fn a_restored_folder_keeps_full_access_for_its_owner_even_with_an_acl() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::create_dir(&source).unwrap();
    // user::r-x, user:nobody:r-x, group::r-x, mask::r-x, other::---
    let mut acl = 2_u32.to_le_bytes().to_vec();
    for (tag, permissions, id) in [
        (1_u16, 5_u16, u32::MAX),
        (2, 5, 65534),
        (4, 5, u32::MAX),
        (0x10, 5, u32::MAX),
        (0x20, 0, u32::MAX),
    ] {
        acl.extend(tag.to_le_bytes());
        acl.extend(permissions.to_le_bytes());
        acl.extend(id.to_le_bytes());
    }
    rustix::fs::setxattr(
        &source,
        "system.posix_acl_access",
        &acl,
        rustix::fs::XattrFlags::empty(),
    )
    .unwrap();
    let held = File::open(&source).unwrap();
    let attributes = super::super::DirectoryAttributes {
        metadata: held.metadata().unwrap(),
        mode: None,
        extended: super::super::linux_extended_attributes::read(&held).unwrap(),
    };
    assert_eq!(attributes.metadata.mode() & 0o777, 0o550);
    let copy = root.path().join("copy");
    std::fs::create_dir(&copy).unwrap();
    restore_directory(&File::open(&copy).unwrap(), &attributes).unwrap();
    let mode = std::fs::metadata(&copy).unwrap().mode() & 0o777;
    assert_eq!(mode, 0o750);
    std::fs::write(copy.join("still-writable"), b"").unwrap();
    // The named entry survives the owner's widened access.
    let kept = super::super::linux_extended_attributes::read(&File::open(&copy).unwrap()).unwrap();
    assert_eq!(kept.0.len(), 1);
    assert_eq!(&kept.0[0].1[12..20], &[2, 0, 5, 0, 0xfe, 0xff, 0, 0]);
}

/// A FAT volume mounted for the user: `OXYDE_TEST_VFAT=<folder on it>`.
#[test]
fn special_bits_do_not_stop_a_copy_to_fat() {
    let Some(target) = std::env::var_os("OXYDE_TEST_VFAT").map(std::path::PathBuf::from) else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("shared");
    std::fs::create_dir(&source).unwrap();
    std::fs::set_permissions(&source, Permissions::from_mode(0o3775)).unwrap();
    std::fs::write(source.join("tool"), b"x").unwrap();
    std::fs::set_permissions(source.join("tool"), Permissions::from_mode(0o4755)).unwrap();
    let copy = target.join("shared-copy");
    let _ = std::fs::remove_dir_all(&copy);
    std::fs::create_dir(&copy).unwrap();
    copy_all(&source.join("tool"), &copy.join("tool"), None).unwrap();
    let held = File::open(&source).unwrap();
    let attributes = super::super::DirectoryAttributes {
        metadata: held.metadata().unwrap(),
        mode: None,
        extended: super::super::linux_extended_attributes::read(&held).unwrap(),
    };
    restore_directory(&File::open(&copy).unwrap(), &attributes).unwrap();
    assert_eq!(std::fs::read(copy.join("tool")).unwrap(), b"x");
    std::fs::remove_dir_all(&copy).unwrap();
}

#[test]
fn a_small_file_never_asks_which_device_holds_it() {
    let root = tempfile::tempdir().unwrap();
    let parent = File::open(root.path()).unwrap();
    let output = File::create(root.path().join("out")).unwrap();
    let mut writeback = Writeback::new(&parent);
    writeback.advance(&output, SOLID_WINDOW - 1);
    assert!(writeback.solid.is_none());
}

#[test]
fn writeback_waits_one_window_behind_the_copy() {
    let root = tempfile::tempdir().unwrap();
    let parent = File::open(root.path()).unwrap();
    let output = File::create(root.path().join("out")).unwrap();
    output.set_len(3 * WRITEBACK_WINDOW).unwrap();
    let mut writeback = Writeback::new(&parent);
    writeback.solid = Some(false);
    writeback.advance(&output, WRITEBACK_WINDOW - 1);
    assert_eq!((writeback.waited, writeback.started), (0, 0));
    writeback.advance(&output, WRITEBACK_WINDOW);
    assert_eq!((writeback.waited, writeback.started), (0, WRITEBACK_WINDOW));
    writeback.advance(&output, 2 * WRITEBACK_WINDOW + 1);
    assert_eq!(
        (writeback.waited, writeback.started),
        (WRITEBACK_WINDOW, 2 * WRITEBACK_WINDOW + 1)
    );
}

#[test]
fn a_solid_state_disk_starts_writing_sooner_and_is_never_waited_for() {
    let root = tempfile::tempdir().unwrap();
    let parent = File::open(root.path()).unwrap();
    let output = File::create(root.path().join("out")).unwrap();
    output.set_len(3 * SOLID_WINDOW).unwrap();
    let mut writeback = Writeback::new(&parent);
    writeback.solid = Some(true);
    writeback.advance(&output, SOLID_WINDOW - 1);
    assert_eq!(writeback.started, 0);
    writeback.advance(&output, SOLID_WINDOW);
    assert_eq!(writeback.started, SOLID_WINDOW);
    writeback.advance(&output, 2 * SOLID_WINDOW);
    assert_eq!(writeback.started, 2 * SOLID_WINDOW);
}

#[test]
fn a_copy_spanning_several_windows_is_intact() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let data = pattern(2 * WRITEBACK_WINDOW as usize + 4097);
    std::fs::write(&source, &data).unwrap();
    let destination = root.path().join("copy");
    copy_all(&source, &destination, None).unwrap();
    assert!(std::fs::read(&destination).unwrap() == data);
}

#[test]
fn what_is_written_is_reported_up_to_the_whole_and_can_be_read_back() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let content = pattern(KERNEL_CHUNK + 12_345);
    std::fs::write(&source, &content).unwrap();
    let parent = File::open(root.path()).unwrap();
    let mut reported = Vec::new();
    let transferred = copy(
        &source,
        &root.path().join("copy"),
        None,
        &parent,
        &mut |_| Ok(()),
        &mut |output, bytes, size| {
            assert_eq!(size, content.len() as u64);
            let mut last = [0];
            output.read_exact_at(&mut last, bytes - 1).unwrap();
            assert_eq!(last[0], content[bytes as usize - 1]);
            reported.push(bytes);
        },
        &mut |_| Ok(()),
    )
    .unwrap();
    // Shared blocks were never written.
    if transferred == super::super::Transferred::Shared {
        assert!(reported.is_empty());
        return;
    }
    assert!(reported.is_sorted());
    assert_eq!(reported.last(), Some(&(content.len() as u64)));
}

/// `OXYDE_TEST_SHARED_BLOCKS` names a folder of a volume that shares blocks (Btrfs, XFS).
#[test]
#[ignore = "requires OXYDE_TEST_SHARED_BLOCKS"]
fn a_copy_on_a_volume_that_shares_blocks_says_so() {
    let folder = std::env::var_os("OXYDE_TEST_SHARED_BLOCKS").unwrap();
    let root = tempfile::tempdir_in(folder).unwrap();
    let source = root.path().join("source");
    let content = pattern(3 * BUFFER + 77);
    std::fs::write(&source, &content).unwrap();
    let parent = File::open(root.path()).unwrap();
    let destination = root.path().join("copy");
    let transferred = copy(
        &source,
        &destination,
        None,
        &parent,
        &mut |_| Ok(()),
        &mut |_, _, _| {},
        &mut |_| Ok(()),
    )
    .unwrap();
    assert_eq!(transferred, super::super::Transferred::Shared);
    // Writing to the source later leaves the copy alone.
    std::fs::write(&source, b"changed").unwrap();
    assert_eq!(std::fs::read(&destination).unwrap(), content);
}

/// A volume without owners mounted writable by all gives its files to root.
#[test]
fn a_file_of_another_user_keeps_its_mode_without_an_error() {
    let foreign = File::open("/etc/passwd").unwrap();
    let status = foreign.metadata().unwrap();
    let root = tempfile::tempdir().unwrap();
    if status.uid() == root.path().metadata().unwrap().uid() {
        return;
    }
    set_mode(&foreign, 0o600).unwrap();
    set_mode(&foreign, 0o4755).unwrap();
    assert_eq!(foreign.metadata().unwrap().mode(), status.mode());
}

#[test]
fn what_a_volume_refuses_is_told_once_for_all_its_files() {
    // Of no volume mounted here.
    let (one, other) = (u64::MAX, u64::MAX - 1);
    assert!(first_refusal(one, "Mode"));
    assert!(!first_refusal(one, "Mode"));
    assert!(first_refusal(one, "Dates") && first_refusal(other, "Mode"));
    assert!(!first_refusal(one, "Mode"));
}

/// Makes the kernel answer `error` to this thread's copies between descriptors.
fn refuse_kernel_copies(error: i32) {
    let step = |code: u32, k: u32, jt: u8, jf: u8| libc::sock_filter {
        code: code as u16,
        jt,
        jf,
        k,
    };
    let mut filter = [
        step(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, 0, 0, 0),
        step(
            libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K,
            libc::SYS_copy_file_range as u32,
            0,
            1,
        ),
        step(
            libc::BPF_RET | libc::BPF_K,
            libc::SECCOMP_RET_ERRNO | error as u32,
            0,
            0,
        ),
        step(libc::BPF_RET | libc::BPF_K, libc::SECCOMP_RET_ALLOW, 0, 0),
    ];
    let program = libc::sock_fprog {
        len: filter.len() as u16,
        filter: filter.as_mut_ptr(),
    };
    // SAFETY: the program lives until the calls return, and only binds this thread.
    unsafe {
        assert_eq!(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0), 0);
        assert_eq!(
            libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program),
            0
        );
    }
}

#[test]
fn a_copy_the_kernel_refuses_is_made_by_reading_and_writing() {
    for error in [libc::EACCES, libc::EPERM, libc::ENOENT, libc::ETXTBSY] {
        std::thread::spawn(move || {
            refuse_kernel_copies(error);
            let root = tempfile::tempdir().unwrap();
            let source = root.path().join("source");
            let content = pattern(3 * BUFFER + 7);
            std::fs::write(&source, &content).unwrap();
            let destination = root.path().join("copy");
            copy_all(&source, &destination, None).unwrap();
            assert_eq!(std::fs::read(&destination).unwrap(), content);
        })
        .join()
        .unwrap();
    }
    // A full disk stays an error.
    std::thread::spawn(|| {
        refuse_kernel_copies(libc::ENOSPC);
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        std::fs::write(&source, b"content").unwrap();
        let error = copy_all(&source, &root.path().join("copy"), None).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::ENOSPC));
    })
    .join()
    .unwrap();
}
