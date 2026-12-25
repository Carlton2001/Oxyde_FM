//! Dates of a device: days since 30 December 1899 of the local time.
use super::super::windows_com::PropertyValue;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
    TzSpecificLocalTimeToSystemTime,
};
use windows::Win32::System::Variant::VT_DATE;

const DAY: f64 = 86_400_000.0;
/// Days from 1601, where Windows dates start, to 30 December 1899.
const EPOCH: f64 = 109_205.0;
/// Milliseconds from 1601 to 1970.
const UNIX: u64 = 11_644_473_600_000;

/// Unix milliseconds.
pub(super) fn read(value: &PropertyValue) -> Option<u64> {
    let value = unsafe { &value.as_ref().Anonymous.Anonymous };
    (value.vt == VT_DATE)
        .then(|| unsafe { value.Anonymous.date })
        .and_then(unix_milliseconds)
}

/// The value to give a device for a date in Unix milliseconds.
pub(super) fn value(milliseconds: u64) -> Option<PROPVARIANT> {
    let mut value = PROPVARIANT::default();
    unsafe {
        let inner = &mut value.Anonymous.Anonymous;
        inner.vt = VT_DATE;
        inner.Anonymous.date = device_date(milliseconds)?;
    }
    Some(value)
}

fn file_time(milliseconds: u64) -> FILETIME {
    let ticks = milliseconds * 10_000;
    FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    }
}

fn milliseconds(time: FILETIME) -> u64 {
    ((u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)) / 10_000
}

/// `time`, in milliseconds since 1601, converted by `convert`.
fn converted(
    time: u64,
    convert: impl FnOnce(&SYSTEMTIME, &mut SYSTEMTIME) -> windows::core::Result<()>,
) -> Option<u64> {
    let (mut from, mut to) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let mut result = FILETIME::default();
    unsafe {
        FileTimeToSystemTime(&file_time(time), &mut from).ok()?;
        convert(&from, &mut to).ok()?;
        SystemTimeToFileTime(&to, &mut result).ok()?;
    }
    Some(milliseconds(result))
}

fn unix_milliseconds(date: f64) -> Option<u64> {
    let local = ((date + EPOCH) * DAY).round();
    if !(0.0..1e15).contains(&local) {
        return None;
    }
    converted(local as u64, |local, utc| unsafe {
        TzSpecificLocalTimeToSystemTime(None, local, utc)
    })?
    .checked_sub(UNIX)
    .filter(|date| *date > 0)
}

fn device_date(unix: u64) -> Option<f64> {
    let utc = unix.checked_add(UNIX).filter(|time| *time < 1u64 << 49)?;
    let local = converted(utc, |utc, local| unsafe {
        SystemTimeToTzSpecificLocalTime(None, utc, local)
    })?;
    Some(local as f64 / DAY - EPOCH)
}

#[cfg(test)]
#[path = "tests/dates.rs"]
mod tests;
