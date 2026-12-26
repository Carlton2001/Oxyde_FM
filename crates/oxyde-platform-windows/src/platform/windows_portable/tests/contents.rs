use super::*;

#[test]
fn a_storage_takes_what_neither_it_nor_its_device_refuses() {
    let read_write = Some(WPD_STORAGE_ACCESS_CAPABILITY_READWRITE.0 as u32);
    let deletions = Some(WPD_STORAGE_ACCESS_CAPABILITY_READ_ONLY_WITH_OBJECT_DELETION.0 as u32);
    let fixed = Some(WPD_STORAGE_ACCESS_CAPABILITY_READ_ONLY_WITHOUT_OBJECT_DELETION.0 as u32);
    assert_eq!(takes(read_write, false, false), Takes::Files);
    assert_eq!(takes(None, false, false), Takes::Files);
    assert_eq!(takes(deletions, false, false), Takes::Deletions);
    // Some devices call writable a storage that no command can write to.
    assert_eq!(takes(read_write, true, false), Takes::Deletions);
    assert_eq!(takes(read_write, true, true), Takes::Nothing);
    assert_eq!(takes(deletions, false, true), Takes::Nothing);
    assert_eq!(takes(fixed, false, false), Takes::Nothing);
}

#[test]
fn a_file_is_read_part_by_part_to_its_end() {
    let file: Vec<u8> = (0..10).collect();
    let read = |size: u64, stop: usize| {
        let (mut offsets, mut received) = (Vec::new(), Vec::new());
        let mut part = |offset: u64| {
            offsets.push(offset);
            let left = &file[(offset as usize).min(file.len())..];
            Ok(Some(left[..left.len().min(4)].to_vec()))
        };
        let read = by_parts(size, &mut part, &mut |bytes| {
            received.extend_from_slice(bytes);
            if received.len() >= stop {
                return Err(super::super::session::cancelled());
            }
            Ok(())
        });
        (read.map_err(|error| error.kind()), offsets, received)
    };
    assert_eq!(read(10, 100), (Ok(true), vec![0, 4, 8], file.clone()));
    // Nothing is asked past the end, which some devices refuse.
    assert_eq!(read(8, 100), (Ok(true), vec![0, 4], file[..8].to_vec()));
    // Shorter than its folder announced.
    assert_eq!(read(20, 100), (Ok(true), vec![0, 4, 8, 10], file.clone()));
    // Given up between two parts, without asking for the next.
    let stopped = Err(io::ErrorKind::Interrupted);
    assert_eq!(read(10, 4), (stopped, vec![0], file[..4].to_vec()));
    let none = by_parts(10, &mut |_| Ok(None), &mut |_| panic!("nothing to receive"));
    assert!(!none.unwrap());
}
