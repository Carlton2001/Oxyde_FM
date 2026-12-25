//! The properties of a whole folder asked at once.
use super::session::{cancelled, failure, wide};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::{implement, Interface, Ref, Result, GUID, HRESULT, PCWSTR};
use windows::Win32::Devices::PortableDevices::*;

/// How long a device may stay silent before its files are asked one by one.
const SILENCE: Duration = Duration::from_secs(10);

/// Says that the device answers, then that it is done. The answers themselves split each
/// object and lack its dates: the driver keeps them, and gives them whole afterwards.
#[implement(IPortableDevicePropertiesBulkCallback)]
struct Progress(Sender<bool>);

impl IPortableDevicePropertiesBulkCallback_Impl for Progress_Impl {
    fn OnStart(&self, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnProgress(&self, _: *const GUID, _: Ref<IPortableDeviceValuesCollection>) -> Result<()> {
        let _ = self.0.send(false);
        Ok(())
    }
    fn OnEnd(&self, _: *const GUID, _: HRESULT) -> Result<()> {
        let _ = self.0.send(true);
        Ok(())
    }
}

/// Has the driver read the properties of all that the folder `parent` holds. A device that
/// cannot is no failure: they are then read one by one.
pub(super) fn prepare(
    properties: &IPortableDeviceProperties,
    parent: &str,
    keys: &IPortableDeviceKeyCollection,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let Ok(bulk) = properties.cast::<IPortableDevicePropertiesBulk>() else {
        return Ok(());
    };
    let parent = wide(parent);
    let (sender, progress) = channel();
    let callback: IPortableDevicePropertiesBulkCallback = Progress(sender).into();
    let started = unsafe {
        bulk.QueueGetValuesByObjectFormat(
            &WPD_OBJECT_FORMAT_ALL,
            PCWSTR(parent.as_ptr()),
            1,
            keys,
            &callback,
        )
        .and_then(|context| bulk.Start(&context).map(|()| context))
    };
    let context = match started {
        Ok(context) => context,
        Err(error) => {
            log::debug!("No bulk listing on this device: {}", failure(error));
            return Ok(());
        }
    };
    let mut heard = Instant::now();
    loop {
        match progress.recv_timeout(Duration::from_millis(100)) {
            Ok(true) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(false) => heard = Instant::now(),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let stopped = cancel.load(Ordering::Acquire);
        if stopped || heard.elapsed() >= SILENCE {
            let _ = unsafe { bulk.Cancel(&context) };
            return if stopped { Err(cancelled()) } else { Ok(()) };
        }
    }
}
