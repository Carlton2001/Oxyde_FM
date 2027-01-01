use super::VolumeError;
use crate::models::DriveInfo;
use shares::{ShareDetails, SHARES};

mod discs;
mod shares;

fn mounted_drive_label(volume_label: String, remote_path: Option<&str>) -> String {
    let mut parts = remote_path
        .and_then(|path| path.strip_prefix("\\\\"))
        .map(|path| path.split('\\').filter(|part| !part.is_empty()))
        .into_iter()
        .flatten();
    let host = parts.next();
    if let Some(name) = parts.next() {
        if !name.eq_ignore_ascii_case("DavWWWRoot") {
            return name.to_string();
        }
        // WebDAV mappings all share `DavWWWRoot`: name them by their folder, or their host.
        if let Some(name) = parts
            .last()
            .or(host.map(|host| host.split('@').next().unwrap_or(host)))
        {
            return name.to_string();
        }
    }
    if volume_label.is_empty() {
        "Local Disk".to_string()
    } else {
        volume_label
    }
}

#[cfg(test)]
mod label_tests {
    use super::mounted_drive_label;

    #[test]
    fn mapped_drive_uses_share_name_instead_of_remote_volume_label() {
        for path in [
            "\\\\SERVEUR\\Partage commun",
            "\\\\SERVEUR\\Partage commun\\",
            "\\\\SERVEUR\\Partage commun\\folder",
        ] {
            assert_eq!(
                mounted_drive_label("Data".into(), Some(path)),
                "Partage commun"
            );
        }
        assert_eq!(mounted_drive_label("Data".into(), None), "Data");
        assert_eq!(
            mounted_drive_label("Data".into(), Some("\\\\SERVEUR")),
            "Data"
        );
        assert_eq!(mounted_drive_label(String::new(), None), "Local Disk");
    }

    #[test]
    fn webdav_drive_uses_its_folder_or_host_rather_than_davwwwroot() {
        assert_eq!(
            mounted_drive_label(
                String::new(),
                Some("\\\\cloud.example@SSL\\DavWWWRoot\\remote.php\\files")
            ),
            "files"
        );
        assert_eq!(
            mounted_drive_label(
                String::new(),
                Some("\\\\cloud.example@SSL@8443\\DavWWWRoot")
            ),
            "cloud.example"
        );
        assert_eq!(
            mounted_drive_label(String::new(), Some("\\\\nas\\davwwwroot\\")),
            "nas"
        );
    }
}

/// Vendor and product of a `STORAGE_DEVICE_DESCRIPTOR`, whose strings sit at offsets from
/// its start (`VendorIdOffset` at 12, `ProductIdOffset` at 16; 0 when absent), NUL-ended
/// and often padded with spaces. NVMe disks leave the vendor empty or generic.
fn device_descriptor_model(descriptor: &[u8]) -> Option<String> {
    let text = |at: usize| -> Option<String> {
        let offset = u32::from_le_bytes(descriptor.get(at..at + 4)?.try_into().ok()?) as usize;
        if offset == 0 {
            return None;
        }
        let bytes = descriptor.get(offset..)?;
        let end = bytes
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(bytes.len());
        let text = String::from_utf8_lossy(&bytes[..end]).trim().to_string();
        (!text.is_empty()).then_some(text)
    };
    let product = text(16)?;
    match text(12) {
        Some(vendor)
            if !vendor.eq_ignore_ascii_case("NVMe")
                && !product
                    .to_ascii_lowercase()
                    .starts_with(&vendor.to_ascii_lowercase()) =>
        {
            Some(format!("{vendor} {product}"))
        }
        _ => Some(product),
    }
}

#[cfg(test)]
mod descriptor_tests {
    use super::device_descriptor_model;

    fn descriptor(vendor: &str, product: &str) -> Vec<u8> {
        let mut bytes = vec![0u8; 40];
        let put = |at: usize, text: &str, bytes: &mut Vec<u8>| {
            if text.is_empty() {
                return;
            }
            let offset = bytes.len() as u32;
            bytes[at..at + 4].copy_from_slice(&offset.to_le_bytes());
            bytes.extend_from_slice(text.as_bytes());
            bytes.push(0);
        };
        put(12, vendor, &mut bytes);
        put(16, product, &mut bytes);
        bytes
    }

    #[test]
    fn disk_models_join_vendor_and_product_once() {
        assert_eq!(
            device_descriptor_model(&descriptor("Kingston", "DataTraveler 3.0 ")),
            Some("Kingston DataTraveler 3.0".into())
        );
        assert_eq!(
            device_descriptor_model(&descriptor("NVMe    ", "Corsair MP600 CORE XT")),
            Some("Corsair MP600 CORE XT".into())
        );
        assert_eq!(
            device_descriptor_model(&descriptor("WDC", "WDC WD40EFRX")),
            Some("WDC WD40EFRX".into())
        );
        assert_eq!(device_descriptor_model(&descriptor("", "")), None);
        assert_eq!(device_descriptor_model(&[0u8; 8]), None);
    }
}

pub fn list_drive_roots() -> Vec<DriveInfo> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDriveStringsW};
    let mut buffer = [0u16; 260];
    let length = unsafe { GetLogicalDriveStringsW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Vec::new();
    }
    String::from_utf16_lossy(&buffer[..length])
        .split('\0')
        .filter(|path| !path.is_empty())
        .filter_map(|path| {
            let wide: Vec<_> = path.encode_utf16().chain(std::iter::once(0)).collect();
            let kind = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
            let drive_type = match kind {
                2 => "removable",
                3 => "fixed",
                4 => "remote",
                5 => "cdrom",
                0 | 1 => return None,
                _ => "unknown",
            };
            Some(DriveInfo {
                path: path.into(),
                label: "Local Disk".into(),
                drive_type: drive_type.into(),
                total_bytes: 0,
                free_bytes: 0,
                media_type: None,
                physical_id: None,
                remote_path: None,
                file_system: None,
                volume_bytes: 0,
                volume_id: None,
                device: None,
                disk_model: None,
                locked: false,
            })
        })
        .collect()
}

/// PnP interface notifications need no open volume/directory handles.
pub fn watch_drive_changes(
    revision: std::sync::Arc<crate::utils::change_signal::ChangeSignal>,
) -> Result<Box<dyn Send>, String> {
    use crate::utils::change_signal::ChangeSignal;
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Devices::PortableDevices::GUID_DEVINTERFACE_WPD;
    use windows::Win32::System::Ioctl::{GUID_DEVINTERFACE_DISK, GUID_DEVINTERFACE_VOLUME};
    struct Registration {
        handles: Vec<usize>,
        // Stable Arc allocation remains alive until all callbacks are unregistered.
        revision: std::sync::Arc<ChangeSignal>,
        _discs: Option<discs::DiscWatch>,
    }
    impl Drop for Registration {
        fn drop(&mut self) {
            for handle in self.handles.drain(..) {
                unsafe {
                    CM_Unregister_Notification(HCMNOTIFICATION(handle as *mut _));
                }
            }
        }
    }
    unsafe extern "system" fn callback(
        _notification: HCMNOTIFICATION,
        context: *const std::ffi::c_void,
        action: CM_NOTIFY_ACTION,
        _data: *const CM_NOTIFY_EVENT_DATA,
        _size: u32,
    ) -> u32 {
        if action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL
            || action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL
        {
            // No IO or UI access inside a PnP callback: counters and a wake.
            super::windows_portable::changed();
            unsafe { &*context.cast::<ChangeSignal>() }.notify();
        }
        0
    }
    super::windows_portable::wake_with(&revision);
    let mut registration = Registration {
        handles: Vec::new(),
        _discs: discs::DiscWatch::start(revision.clone()),
        revision,
    };
    for guid in [
        GUID_DEVINTERFACE_DISK,
        GUID_DEVINTERFACE_VOLUME,
        // Phones and cameras.
        GUID_DEVINTERFACE_WPD,
    ] {
        let filter = CM_NOTIFY_FILTER {
            cbSize: std::mem::size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            u: CM_NOTIFY_FILTER_0 {
                DeviceInterface: CM_NOTIFY_FILTER_0_0 { ClassGuid: guid },
            },
            ..Default::default()
        };
        let mut handle = HCMNOTIFICATION::default();
        let status = unsafe {
            CM_Register_Notification(
                &filter,
                Some(std::sync::Arc::as_ptr(&registration.revision).cast()),
                Some(callback),
                &mut handle,
            )
        };
        if status != CR_SUCCESS {
            return Err(format!(
                "PnP notification registration failed: {}",
                status.0
            ));
        }
        registration.handles.push(handle.0 as usize);
    }
    Ok(Box::new(registration))
}

/// Whether `path` is the root of a CD or DVD drive, or of a mounted disc image.
pub(super) fn is_disc_drive(path: &str) -> bool {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    const DRIVE_CDROM: u32 = 5;
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { GetDriveTypeW(windows::core::PCWSTR(wide.as_ptr())) == DRIVE_CDROM }
}

/// Resolve the mounted volume to its physical disk, then ask PnP for safe removal.
pub fn eject_drive(path: &str) -> Result<(), VolumeError> {
    use windows::core::PCWSTR;
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{
        GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    let bytes = path.as_bytes();
    if !(bytes.len() == 2 || bytes.len() == 3)
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || (bytes.len() == 3 && !matches!(bytes[2], b'\\' | b'/'))
    {
        return Err(VolumeError::Other("Invalid drive root".into()));
    }
    unsafe fn disk_number(path: PCWSTR) -> Result<STORAGE_DEVICE_NUMBER, String> {
        let handle = unsafe {
            CreateFileW(
                path,
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .map_err(|error| error.to_string())?;
        let mut number = STORAGE_DEVICE_NUMBER::default();
        let mut returned = 0;
        let result = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_GET_DEVICE_NUMBER,
                None,
                0,
                Some(&mut number as *mut _ as *mut _),
                std::mem::size_of_val(&number) as u32,
                Some(&mut returned),
                None,
            )
        };
        let _ = unsafe { CloseHandle(handle) };
        result.map_err(|error| error.to_string())?;
        Ok(number)
    }

    let volume: Vec<u16> = format!("\\\\.\\{}:", bytes[0] as char)
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let target = disk_number(PCWSTR(volume.as_ptr())).map_err(VolumeError::Other)?;
        let devices = SetupDiGetClassDevsW(
            Some(&GUID_DEVINTERFACE_DISK),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
        .map_err(|error| VolumeError::Other(error.to_string()))?;
        // Always destroy the device list, including on early errors in the closure.
        let result = (|| {
            let mut index = 0;
            loop {
                let mut interface = SP_DEVICE_INTERFACE_DATA {
                    cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                    ..Default::default()
                };
                if SetupDiEnumDeviceInterfaces(
                    devices,
                    None,
                    &GUID_DEVINTERFACE_DISK,
                    index,
                    &mut interface,
                )
                .is_err()
                {
                    break;
                }
                index += 1;
                let mut required = 0;
                let _ = SetupDiGetDeviceInterfaceDetailW(
                    devices,
                    &interface,
                    None,
                    0,
                    Some(&mut required),
                    None,
                );
                if required < std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
                    continue;
                }
                // Pointer-sized allocation keeps the variable-length structure aligned.
                let mut buffer =
                    vec![0usize; (required as usize).div_ceil(std::mem::size_of::<usize>())];
                let detail = buffer
                    .as_mut_ptr()
                    .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
                (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                let mut info = SP_DEVINFO_DATA {
                    cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                    ..Default::default()
                };
                if SetupDiGetDeviceInterfaceDetailW(
                    devices,
                    &interface,
                    Some(detail),
                    required,
                    None,
                    Some(&mut info),
                )
                .is_err()
                {
                    continue;
                }
                let device_path = PCWSTR(std::ptr::addr_of!((*detail).DevicePath).cast());
                let Ok(number) = disk_number(device_path) else {
                    continue;
                };
                if number.DeviceNumber != target.DeviceNumber
                    || number.DeviceType != target.DeviceType
                {
                    continue;
                }
                // Stop at the first physically removable node in the disk's ancestry.
                let mut node = info.DevInst;
                loop {
                    let mut capabilities = 0u32;
                    let mut length = std::mem::size_of_val(&capabilities) as u32;
                    if CM_Get_DevNode_Registry_PropertyW(
                        node,
                        CM_DRP_CAPABILITIES,
                        None,
                        Some(std::ptr::addr_of_mut!(capabilities).cast()),
                        &mut length,
                        0,
                    ) != CR_SUCCESS
                    {
                        return Err(VolumeError::Other(
                            "Cannot query device removal capabilities".into(),
                        ));
                    }
                    if capabilities & CM_DEVCAP_REMOVABLE.0 != 0 {
                        break;
                    }
                    let mut parent = 0;
                    if CM_Get_Parent(&mut parent, node, 0) != CR_SUCCESS {
                        return Err(VolumeError::Other(
                            "No removable device found for this drive".into(),
                        ));
                    }
                    node = parent;
                }
                let mut veto = PNP_VETO_TYPE::default();
                let mut name = [0u16; 260];
                let started = std::time::Instant::now();
                let result = CM_Request_Device_EjectW(node, Some(&mut veto), Some(&mut name), 0);
                log::debug!(
                    "USB ejection: disk {}, node {}, result {}, veto {}",
                    target.DeviceNumber,
                    node,
                    result.0,
                    veto.0
                );
                if result == CR_SUCCESS {
                    return Ok(());
                }
                if result == CR_REMOVE_VETOED {
                    let holders = super::windows_eject_holders::holders(node, started);
                    if !holders.is_empty() {
                        return Err(VolumeError::Busy(holders));
                    }
                }
                let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
                return Err(VolumeError::Other(format!(
                    "Windows PnP: code {}, veto {} ({})",
                    result.0,
                    veto.0,
                    String::from_utf16_lossy(&name[..end])
                )));
            }
            Err(VolumeError::Other(
                "Cannot identify the physical device for this drive".into(),
            ))
        })();
        let _ = SetupDiDestroyDeviceInfoList(devices);
        result
    }
}

#[cfg(test)]
mod eject_tests {
    #[test]
    fn native_drive_notifications_can_be_registered_and_released() {
        let revision = std::sync::Arc::new(crate::utils::change_signal::ChangeSignal::new());
        let guard = super::watch_drive_changes(revision.clone()).unwrap();
        drop(guard);
        // Registration context ownership is released after callbacks are unregistered.
        assert_eq!(std::sync::Arc::strong_count(&revision), 1);
    }

    #[test]
    fn rejects_non_volume_targets_before_accessing_devices() {
        for path in [
            "",
            "C",
            "C:\\folder",
            "\\\\server\\share",
            "1:",
            "C:x",
            "é:",
        ] {
            assert_eq!(
                super::eject_drive(path),
                Err(super::VolumeError::Other("Invalid drive root".into()))
            );
        }
    }
}

/// Whether the volume at `root` (`F:\`, a SUBST letter or a mount folder) refuses writes.
pub(super) fn volume_is_read_only(root: &std::path::Path) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
    const FILE_READ_ONLY_VOLUME: u32 = 0x0008_0000;
    let Ok(mut wide) = crate::utils::path_text::wide(root) else {
        return false;
    };
    wide.pop();
    if wide.last() != Some(&u16::from(b'\\')) {
        wide.push(u16::from(b'\\'));
    }
    wide.push(0);
    let mut flags = 0u32;
    unsafe {
        GetVolumeInformationW(
            PCWSTR(wide.as_ptr()),
            None,
            None,
            None,
            Some(&mut flags),
            None,
        )
    }
    .is_ok_and(|_| flags & FILE_READ_ONLY_VOLUME != 0)
}

/// FAT and FAT32 hold no file of 4 GiB or more, and answer one as a full disk.
pub(super) fn largest_file(folder: &std::fs::File) -> Option<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::GetVolumeInformationByHandleW;
    let mut name = [0u16; 32];
    unsafe {
        GetVolumeInformationByHandleW(
            HANDLE(folder.as_raw_handle()),
            None,
            None,
            None,
            None,
            Some(&mut name),
        )
    }
    .ok()?;
    String::from_utf16_lossy(&name)
        .starts_with("FAT")
        .then_some(u64::from(u32::MAX))
}

/// The name, file system and space of the volume at `root`, NUL-terminated, and whether
/// BitLocker keeps it locked. Asks the server of a mapped drive.
fn volume_details(root: &[u16]) -> (ShareDetails, bool) {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumeInformationW};
    let mut details = ShareDetails::default();
    let root = PCWSTR(root.as_ptr());
    let mut name = [0u16; 261];
    let mut file_system = [0u16; 261];
    let information = unsafe {
        GetVolumeInformationW(
            root,
            Some(&mut name),
            None,
            None,
            None,
            Some(&mut file_system),
        )
    };
    let text = |buffer: &[u16]| {
        String::from_utf16_lossy(buffer)
            .trim_matches(char::from(0))
            .to_string()
    };
    if information.is_ok() {
        details.label = text(&name);
        details.file_system = Some(text(&file_system)).filter(|name| !name.is_empty());
    }
    let _ = unsafe {
        GetDiskFreeSpaceExW(
            root,
            Some(&mut details.free_bytes),
            Some(&mut details.total_bytes),
            None,
        )
    };
    let locked = information.is_err_and(|error| super::windows_bitlocker::is_locked(&error));
    (details, locked)
}

pub fn list_drives(skip_hardware_info: bool) -> Vec<DriveInfo> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_CONNECTION_UNAVAIL;
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetDriveTypeW, GetLogicalDriveStringsW, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{
        PropertyStandardQuery, StorageAdapterProperty, StorageDeviceProperty,
        StorageDeviceSeekPenaltyProperty, DEVICE_SEEK_PENALTY_DESCRIPTOR,
        IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_ADAPTER_DESCRIPTOR,
        STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    let mut drives = Vec::new();
    // Mapped drives, their servers asked all at once while the local drives are read.
    let mut asked = Vec::new();
    unsafe {
        let mut buffer = [0u16; 260];
        let len = GetLogicalDriveStringsW(Some(&mut buffer));
        if len > 0 {
            let drive_strings = String::from_utf16_lossy(&buffer[..len as usize]);
            for drive_path in drive_strings.split('\0').filter(|s| !s.is_empty()) {
                let root_path: Vec<u16> = drive_path
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();

                let win_type = GetDriveTypeW(PCWSTR(root_path.as_ptr()));
                if win_type <= 1 {
                    continue;
                }

                let drive_type = match win_type {
                    2 => "removable".to_string(),
                    3 => "fixed".to_string(),
                    4 => "remote".to_string(),
                    5 => "cdrom".to_string(),
                    _ => "unknown".to_string(),
                };

                let mut media_type = None;
                let mut physical_id = None;
                let mut disk_model = None;
                let mut remote_path = None;
                let mut offline = false;

                if win_type == 4 {
                    // Remote drive
                    let mut buffer = [0u16; 1024];
                    let mut size = buffer.len() as u32;
                    let root_path_no_slash: Vec<u16> = drive_path[..2]
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    let status = WNetGetConnectionW(
                        windows::core::PCWSTR(root_path_no_slash.as_ptr()),
                        Some(windows::core::PWSTR(buffer.as_mut_ptr())),
                        &mut size,
                    );
                    // A remembered mapping that is not connected still names its share.
                    offline = status == ERROR_CONNECTION_UNAVAIL;
                    if status.is_ok() || offline {
                        let end = buffer
                            .iter()
                            .position(|unit| *unit == 0)
                            .unwrap_or(buffer.len());
                        remote_path = Some(String::from_utf16_lossy(&buffer[..end]));
                    }
                }

                // A disconnected mapping would make Windows try to reconnect it first,
                // and wait for the network timeout.
                let (details, locked) = if win_type != 4 {
                    volume_details(&root_path)
                } else {
                    if !offline {
                        let share = (drive_path.to_string(), remote_path.clone());
                        SHARES.ask(&share, move || volume_details(&root_path).0);
                        asked.push((drives.len(), share));
                    }
                    Default::default()
                };

                if !skip_hardware_info && (win_type == 3 || win_type == 2 || win_type == 5) {
                    // Fixed, Removable or CD-ROM
                    let drive_root_unf = format!("\\\\.\\{}:", &drive_path[0..1]);
                    let wide_path: Vec<u16> = drive_root_unf
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();

                    let handle = CreateFileW(
                        PCWSTR(wide_path.as_ptr()),
                        0,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        None,
                        OPEN_EXISTING,
                        FILE_FLAG_BACKUP_SEMANTICS,
                        None,
                    );

                    if let Ok(h) = handle {
                        if !h.is_invalid() {
                            // 1. Get Physical ID
                            let mut device_number = STORAGE_DEVICE_NUMBER::default();
                            let mut bytes_returned = 0u32;
                            if DeviceIoControl(
                                h,
                                IOCTL_STORAGE_GET_DEVICE_NUMBER,
                                None,
                                0,
                                Some(&mut device_number as *mut _ as *mut _),
                                std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
                                Some(&mut bytes_returned),
                                None,
                            )
                            .is_ok()
                                // Numbers count per device type: CD-ROM 0 is not disk 0.
                                && device_number.DeviceType == windows::Win32::Storage::FileSystem::FILE_DEVICE_DISK.0
                            {
                                physical_id = Some(format!("Disk {}", device_number.DeviceNumber));
                            }

                            // 2. Detect SSD vs HDD (Seek Penalty); a disc drive is neither.
                            let mut query = STORAGE_PROPERTY_QUERY {
                                PropertyId: StorageDeviceSeekPenaltyProperty,
                                QueryType: PropertyStandardQuery,
                                ..Default::default()
                            };
                            let mut descriptor = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
                            if DeviceIoControl(
                                h,
                                IOCTL_STORAGE_QUERY_PROPERTY,
                                Some(&mut query as *mut _ as *mut _),
                                std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                                Some(&mut descriptor as *mut _ as *mut _),
                                std::mem::size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
                                Some(&mut bytes_returned),
                                None,
                            )
                            .is_ok()
                                && win_type != 5
                            {
                                media_type = Some(if descriptor.IncursSeekPenalty {
                                    "HDD".to_string()
                                } else {
                                    "SSD".to_string()
                                });
                            }

                            // 3. Detect Bus Type (USB, Virtual, etc)
                            let mut adapter_query = STORAGE_PROPERTY_QUERY {
                                PropertyId: StorageAdapterProperty,
                                QueryType: PropertyStandardQuery,
                                ..Default::default()
                            };
                            let mut adapter_desc = STORAGE_ADAPTER_DESCRIPTOR::default();
                            if DeviceIoControl(
                                h,
                                IOCTL_STORAGE_QUERY_PROPERTY,
                                Some(&mut adapter_query as *mut _ as *mut _),
                                std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                                Some(&mut adapter_desc as *mut _ as *mut _),
                                std::mem::size_of::<STORAGE_ADAPTER_DESCRIPTOR>() as u32,
                                Some(&mut bytes_returned),
                                None,
                            )
                            .is_ok()
                            {
                                match adapter_desc.BusType {
                                    7 => {
                                        // BusTypeUsb
                                        media_type = media_type
                                            .map(|m| format!("USB-{}", m))
                                            .or(Some("USB".to_string()));
                                    }
                                    15 => {
                                        // BusTypeFileBackedVirtual
                                        media_type = media_type
                                            .map(|m| format!("IMG-{}", m))
                                            .or(Some("IMAGE".to_string()));
                                    }
                                    _ => {}
                                }
                            }

                            // 4. The disk's make and model, as Device Manager names it.
                            let mut device_query = STORAGE_PROPERTY_QUERY {
                                PropertyId: StorageDeviceProperty,
                                QueryType: PropertyStandardQuery,
                                ..Default::default()
                            };
                            let mut descriptor = [0u8; 1024];
                            if DeviceIoControl(
                                h,
                                IOCTL_STORAGE_QUERY_PROPERTY,
                                Some(&mut device_query as *mut _ as *mut _),
                                std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                                Some(descriptor.as_mut_ptr().cast()),
                                descriptor.len() as u32,
                                Some(&mut bytes_returned),
                                None,
                            )
                            .is_ok()
                            {
                                let length = (bytes_returned as usize).min(descriptor.len());
                                disk_model = device_descriptor_model(&descriptor[..length]);
                            }

                            let _ = windows::Win32::Foundation::CloseHandle(h);
                        }
                    }
                }

                if media_type.is_none() && win_type == 5 {
                    media_type = Some("CD/DVD".to_string());
                } else if win_type == 4 {
                    media_type = Some("NAS".to_string());
                    physical_id = Some("Network".to_string());
                }

                drives.push(DriveInfo {
                    path: drive_path.to_string(),
                    label: mounted_drive_label(details.label, remote_path.as_deref()),
                    drive_type,
                    total_bytes: details.total_bytes,
                    free_bytes: details.free_bytes,
                    media_type,
                    physical_id,
                    remote_path,
                    file_system: details.file_system,
                    volume_bytes: 0,
                    volume_id: None,
                    device: None,
                    disk_model,
                    locked,
                });
            }
        }
    }

    for (index, share) in asked {
        let details = SHARES.answer(&share);
        let drive = &mut drives[index];
        drive.label = mounted_drive_label(details.label, drive.remote_path.as_deref());
        drive.file_system = details.file_system;
        drive.total_bytes = details.total_bytes;
        drive.free_bytes = details.free_bytes;
    }

    // Sort drives alphabetically
    drives.sort_by(|a, b| a.path.cmp(&b.path));
    drives
}

#[cfg(test)]
#[path = "windows_drives/tests/read_only.rs"]
mod tests;
