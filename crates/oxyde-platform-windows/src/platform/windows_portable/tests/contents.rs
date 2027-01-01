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
fn a_partial_file_is_told_from_those_of_other_programs() {
    let item = |id: &str, name: &str, is_dir| Item {
        id: id.into(),
        name: name.into(),
        is_dir,
        is_hidden: false,
        is_system: false,
        size: 0,
        modified: None,
        created: None,
    };
    let found = |new: &[Item]| partial(new, "x.bin").map(|item| item.map(|item| item.id.clone()));
    assert_eq!(found(&[]), Ok(None));
    let (other, folder) = (item("o1", "y.bin", false), item("o2", "x.bin", true));
    let ours = item("o3", "x.bin", false);
    assert_eq!(found(&[other.clone(), folder.clone()]), Ok(None));
    let new = [other, folder, ours.clone()];
    assert_eq!(found(&new), Ok(Some("o3".into())));
    assert_eq!(found(&[ours, item("o4", "x.bin", false)]), Err(2));
}

#[test]
fn a_larger_file_than_what_was_given_is_another_programs() {
    // An Android phone asked: a photo it took meanwhile, and a size it does not tell.
    assert!(fits(Some(0), 0, None));
    assert!(fits(Some(300), 300, None));
    assert!(!fits(Some(301), 300, None));
    assert!(!fits(None, 300, None));
    // Another device, whose driver still tells the announced size.
    assert!(fits(Some(1_000), 300, Some(1_000)));
    assert!(!fits(Some(999), 300, Some(1_000)));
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

#[test]
fn a_file_longer_than_announced_is_not_kept_whole() {
    let file: Vec<u8> = (0..100).collect();
    for (most, longest) in [(10, 10), (1000, 100)] {
        let (mut kept, mut given, mut received) = (Vec::new(), 0, Vec::new());
        for piece in file.chunks(3) {
            gather(&mut kept, piece, most, &mut given, &mut |bytes| {
                received.extend_from_slice(bytes);
                Ok(())
            })
            .unwrap();
            assert!(kept.len() <= longest);
            assert_eq!(given, received.len() as u64);
        }
        assert_eq!(kept.is_empty(), most == 10);
        received.extend(kept);
        assert_eq!(received, file);
    }
    // Stopped once it is given, and not before.
    let (mut kept, mut given) = (Vec::new(), 0);
    let mut add = |piece: &[u8]| {
        gather(&mut kept, piece, 4, &mut given, &mut |_| {
            Err(super::super::session::cancelled())
        })
    };
    add(&file[..4]).unwrap();
    assert_eq!(
        add(&file[4..5]).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn a_file_cut_short_does_not_pass_for_a_whole_one() {
    let kept = |received, size, now: Option<u64>| whole(received, size, || now).is_ok();
    assert!(whole(10, 10, || panic!("nothing to ask")).is_ok());
    // The driver had seen it before its end was written.
    assert!(kept(12, 10, None));
    assert!(!kept(8, 10, None));
    assert!(!kept(8, 10, Some(10)));
    // Shortened since the driver saw it.
    assert!(kept(8, 10, Some(8)));
    assert!(!kept(8, 10, Some(9)));
}

#[test]
fn a_pause_between_two_parts_asks_for_none_again() {
    let (mut offsets, mut received, mut paused) = (Vec::new(), Vec::new(), true);
    let mut part = |offset: u64| {
        offsets.push(offset);
        Ok(Some(vec![offset as u8; 4]))
    };
    let read = by_parts(8, &mut part, &mut |bytes| {
        received.push(bytes.to_vec());
        match bytes {
            [4, ..] if std::mem::take(&mut paused) => Err(io::ErrorKind::WouldBlock.into()),
            _ => Ok(()),
        }
    });
    assert!(read.unwrap());
    assert_eq!(received, [vec![0; 4], vec![4; 4], vec![], vec![4; 4]]);
    assert_eq!(offsets, [0, 4]);
}

#[test]
fn a_device_held_by_another_session_is_asked_again() {
    let busy = || io::Error::from(io::ErrorKind::ResourceBusy);
    let (mut asked, mut received) = (0, Vec::new());
    let mut part = |offset: u64| {
        asked += 1;
        match asked {
            1 | 2 | 4 => Err(busy()),
            _ => Ok(Some(vec![offset as u8; 4])),
        }
    };
    let read = by_parts(8, &mut part, &mut |bytes| {
        received.push(bytes.to_vec());
        Ok(())
    });
    assert!(read.unwrap());
    // Given nothing while it waits, once for each refusal.
    let none = Vec::new;
    assert_eq!(received, [none(), none(), vec![0; 4], none(), vec![4; 4]]);

    // Stopped while it waits.
    let mut waits = 0;
    let stopped = in_turn::<()>(&mut || Err(busy()), &mut |_| {
        waits += 1;
        match waits {
            3 => Err(super::super::session::cancelled()),
            _ => Ok(()),
        }
    });
    assert_eq!(stopped.unwrap_err().kind(), io::ErrorKind::Interrupted);
    // Any other refusal is final.
    let refused = in_turn::<()>(&mut || Err(io::ErrorKind::NotConnected.into()), &mut |_| {
        panic!("nothing to wait for")
    });
    assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::NotConnected);
}
