use super::*;
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, DEV_BROADCAST_VOLUME_FLAGS};

#[test]
fn a_disc_put_in_or_taken_out_is_notified_until_the_watch_ends() {
    let signal = Arc::new(ChangeSignal::new());
    let watch = DiscWatch::start(signal.clone()).unwrap();
    let tell = |event: u32, flags: u16| {
        let volume = DEV_BROADCAST_VOLUME {
            dbcv_size: size_of::<DEV_BROADCAST_VOLUME>() as u32,
            dbcv_devicetype: DBT_DEVTYP_VOLUME.0,
            dbcv_unitmask: 1 << 3,
            dbcv_flags: DEV_BROADCAST_VOLUME_FLAGS(flags),
            ..Default::default()
        };
        let window = HWND(watch.window as *mut _);
        let data = LPARAM(std::ptr::from_ref(&volume) as isize);
        unsafe {
            SendMessageW(
                window,
                WM_DEVICECHANGE,
                Some(WPARAM(event as usize)),
                Some(data),
            )
        };
        signal.value()
    };
    assert_eq!(tell(DBT_DEVICEARRIVAL, DBTF_MEDIA.0), 1);
    assert_eq!(tell(DBT_DEVICEREMOVECOMPLETE, DBTF_MEDIA.0), 2);
    // A drive that comes with its letter is notified as a device.
    assert_eq!(tell(DBT_DEVICEARRIVAL, 0), 2);
    drop(watch);
    assert_eq!(Arc::strong_count(&signal), 1);
}
