//! What a device that shares nothing yet reports: a phone unlocked, or told to share its
//! files without being plugged in again.
use super::super::windows_com::take_string;
use windows::core::{implement, Ref, Result, PCWSTR};
use windows::Win32::Devices::PortableDevices::*;

/// Listens to a device until dropped.
pub(super) struct Watch {
    device: IPortableDevice,
    cookie: Vec<u16>,
}

#[implement(IPortableDeviceEventCallback)]
struct Listener;

impl IPortableDeviceEventCallback_Impl for Listener_Impl {
    fn OnEvent(&self, _: Ref<IPortableDeviceValues>) -> Result<()> {
        // On a thread of the system: a counter and a wake.
        super::changed();
        super::wake();
        Ok(())
    }
}

impl Watch {
    pub(super) fn start(device: &IPortableDevice) -> Option<Self> {
        let listener: IPortableDeviceEventCallback = Listener.into();
        let advised = unsafe {
            device
                .Advise(0, &listener, None::<&IPortableDeviceValues>)
                .and_then(|cookie| take_string(cookie))
        };
        match advised {
            Ok(cookie) => Some(Self {
                device: device.clone(),
                cookie: super::session::wide(&cookie),
            }),
            Err(error) => {
                log::debug!("Portable device events unavailable: {error}");
                None
            }
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe { self.device.Unadvise(PCWSTR(self.cookie.as_ptr())) };
    }
}
