use super::*;
use windows::core::GUID;
use windows::Win32::System::Ioctl::{DRIVE_LAYOUT_INFORMATION_GPT, PARTITION_STYLE_RAW};

fn mbr(signature: u32) -> DRIVE_LAYOUT_INFORMATION_EX {
    let mut layout = DRIVE_LAYOUT_INFORMATION_EX {
        PartitionStyle: PARTITION_STYLE_MBR.0 as u32,
        ..Default::default()
    };
    layout.Anonymous.Mbr.Signature = signature;
    layout
}

fn gpt(id: u128) -> DRIVE_LAYOUT_INFORMATION_EX {
    let mut layout = DRIVE_LAYOUT_INFORMATION_EX {
        PartitionStyle: PARTITION_STYLE_GPT.0 as u32,
        ..Default::default()
    };
    layout.Anonymous.Gpt = DRIVE_LAYOUT_INFORMATION_GPT {
        DiskId: GUID::from_u128(id),
        ..Default::default()
    };
    layout
}

#[test]
fn a_disk_is_told_by_its_table() {
    assert_eq!(table_id(&mbr(0xA1B2)).as_deref(), Some("mbr:0000a1b2"));
    assert_ne!(table_id(&mbr(1)), table_id(&mbr(2)));
    assert_ne!(table_id(&gpt(1)), table_id(&gpt(2)));
    assert_ne!(table_id(&gpt(1)), table_id(&mbr(1)));
}

#[test]
fn a_disk_without_an_identifier_has_none() {
    assert_eq!(table_id(&mbr(0)), None);
    assert_eq!(table_id(&gpt(0)), None);
    let mut raw = mbr(5);
    raw.PartitionStyle = PARTITION_STYLE_RAW.0 as u32;
    assert_eq!(table_id(&raw), None);
}
