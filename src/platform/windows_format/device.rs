//! A volume or disk opened for its control codes, closed on every exit path.
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;

pub(super) struct Device(HANDLE);

impl Device {
    /// `access` 0 reads only what a device tells anyone: numbers, geometry, partitions.
    pub(super) fn open(path: &str, access: u32) -> windows::core::Result<Self> {
        Self::open_with(path, access, FILE_FLAGS_AND_ATTRIBUTES(0))
    }

    pub(super) fn open_with(
        path: &str,
        access: u32,
        flags: FILE_FLAGS_AND_ATTRIBUTES,
    ) -> windows::core::Result<Self> {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: a terminated path; the handle is owned by the returned value.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                flags,
                None,
            )?
        };
        Ok(Self(handle))
    }

    pub(super) fn handle(&self) -> HANDLE {
        self.0
    }

    /// A control code with no buffer: locks, dismounts, write checks.
    pub(super) fn control(&self, code: u32) -> windows::core::Result<()> {
        let mut returned = 0u32;
        // SAFETY: no buffer; the handle is open.
        unsafe { DeviceIoControl(self.0, code, None, 0, None, 0, Some(&mut returned), None) }
    }

    /// A control code taking `input` and answering nothing.
    pub(super) fn send(&self, code: u32, input: &[u8]) -> windows::core::Result<()> {
        let mut returned = 0u32;
        // SAFETY: the input buffer lives through the call; there is no output.
        unsafe {
            DeviceIoControl(
                self.0,
                code,
                Some(input.as_ptr().cast()),
                input.len() as u32,
                None,
                0,
                Some(&mut returned),
                None,
            )
        }
    }

    /// A control code taking `input` and answering up to `capacity` bytes.
    pub(super) fn exchange(
        &self,
        code: u32,
        input: &[u8],
        capacity: usize,
    ) -> windows::core::Result<Vec<u8>> {
        let mut buffer = vec![0u8; capacity];
        let mut returned = 0u32;
        // SAFETY: both buffers live through the call and their lengths are passed.
        unsafe {
            DeviceIoControl(
                self.0,
                code,
                Some(input.as_ptr().cast()),
                input.len() as u32,
                Some(buffer.as_mut_ptr().cast()),
                buffer.len() as u32,
                Some(&mut returned),
                None,
            )?
        };
        buffer.truncate(returned as usize);
        Ok(buffer)
    }

    /// A control code answering a fixed structure.
    pub(super) fn query<T: Copy>(&self, code: u32) -> windows::core::Result<T> {
        let bytes = self.query_bytes(code, std::mem::size_of::<T>().max(512))?;
        if bytes.len() < std::mem::size_of::<T>() {
            return Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_UNEXPECTED,
            ));
        }
        // SAFETY: the system wrote at least a whole `T`, a plain structure of integers.
        Ok(unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<T>()) })
    }

    /// A control code answering up to `capacity` bytes; the bytes written.
    pub(super) fn query_bytes(&self, code: u32, capacity: usize) -> windows::core::Result<Vec<u8>> {
        let mut buffer = vec![0u8; capacity];
        let mut returned = 0u32;
        // SAFETY: the output buffer is `capacity` bytes long and lives through the call.
        unsafe {
            DeviceIoControl(
                self.0,
                code,
                None,
                0,
                Some(buffer.as_mut_ptr().cast()),
                buffer.len() as u32,
                Some(&mut returned),
                None,
            )?
        };
        buffer.truncate(returned as usize);
        Ok(buffer)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `open` and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
