use super::*;

/// An identifier of `size` bytes, its payload filled with `fill`.
fn id(size: u16, fill: u8) -> Vec<u8> {
    let mut id = size.to_le_bytes().to_vec();
    id.resize(size as usize, fill);
    id
}

fn list(ids: &[Vec<u8>]) -> Vec<u8> {
    let mut list = ids.concat();
    list.extend([0, 0]);
    list
}

/// The folder and the items a `CIDA` holds, each with its terminator.
fn read(bytes: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let count = word(0);
    let lists = (0..=count)
        .map(|index| {
            let start = word(4 + 4 * index);
            let mut end = start;
            while u16::from_le_bytes([bytes[end], bytes[end + 1]]) != 0 {
                end += u16::from_le_bytes([bytes[end], bytes[end + 1]]) as usize;
            }
            bytes[start..end + 2].to_vec()
        })
        .collect::<Vec<_>>();
    (lists[0].clone(), lists[1..].to_vec())
}

#[test]
fn items_of_one_folder_are_given_as_that_folder_and_their_last_ids() {
    let (drive, folder) = (id(6, 1), id(8, 2));
    let (first, second) = (id(5, 3), id(7, 4));
    let bytes = array(&[
        list(&[drive.clone(), folder.clone(), first.clone()]),
        list(&[drive.clone(), folder.clone(), second.clone()]),
    ])
    .unwrap();
    assert_eq!(
        read(&bytes),
        (
            list(&[drive, folder]),
            vec![list(&[first]), list(&[second])]
        )
    );
}

#[test]
fn items_of_several_folders_are_full_lists_under_the_desktop() {
    let (drive, folder) = (id(6, 1), id(8, 2));
    let first = list(&[drive.clone(), folder, id(5, 3)]);
    let second = list(&[drive, id(7, 4)]);
    let bytes = array(&[first.clone(), second.clone()]).unwrap();
    assert_eq!(read(&bytes), (list(&[]), vec![first, second]));
}

#[test]
fn malformed_or_empty_lists_give_no_array() {
    assert_eq!(array(&[list(&[id(6, 1)]), vec![6, 0, 1]]), None);
    assert_eq!(array(&[list(&[id(6, 1)]), vec![1, 0, 0, 0]]), None);
    assert_eq!(array(&[list(&[])]), None);
}
