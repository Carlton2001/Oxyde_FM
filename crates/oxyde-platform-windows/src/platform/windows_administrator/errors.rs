//! What a failure of the elevated file operation means to the user.
use super::super::AdministratorError;
use std::io;
use windows::core::{Error, HRESULT};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_CANCELLED, ERROR_DIR_NOT_EMPTY,
    ERROR_DISK_FULL, ERROR_FILENAME_EXCED_RANGE, ERROR_FILE_NOT_FOUND, ERROR_SHARING_VIOLATION,
    E_ACCESSDENIED, RPC_E_DISCONNECTED, RPC_E_SERVERFAULT, RPC_E_SERVER_DIED,
    RPC_E_SERVER_DIED_DNE, WIN32_ERROR,
};
use windows::Win32::UI::Shell::*;

/// The prompt's answer: dismissed, or forbidden by the policy of this computer.
pub(super) fn not_started(error: Error) -> AdministratorError {
    if error.code() == ERROR_CANCELLED.to_hresult() {
        AdministratorError::Declined
    } else {
        AdministratorError::Unavailable(error.to_string())
    }
}

pub(super) fn failure(error: Error) -> AdministratorError {
    let code = error.code();
    if lost(code) {
        return AdministratorError::Lost(error.to_string());
    }
    let known = match code {
        E_ACCESSDENIED | COPYENGINE_E_ACCESS_DENIED_SRC | COPYENGINE_E_ACCESS_DENIED_DEST => {
            return AdministratorError::Refused(error.to_string())
        }
        COPYENGINE_E_ALREADY_EXISTS_NORMAL
        | COPYENGINE_E_ALREADY_EXISTS_READONLY
        | COPYENGINE_E_ALREADY_EXISTS_SYSTEM
        | COPYENGINE_E_ALREADY_EXISTS_FOLDER
        | COPYENGINE_E_FILE_IS_FLD_DEST
        | COPYENGINE_E_FLD_IS_FILE_DEST => ERROR_ALREADY_EXISTS,
        COPYENGINE_E_DIR_NOT_EMPTY => ERROR_DIR_NOT_EMPTY,
        COPYENGINE_E_PATH_NOT_FOUND_SRC | COPYENGINE_E_PATH_NOT_FOUND_DEST => ERROR_FILE_NOT_FOUND,
        COPYENGINE_E_SHARING_VIOLATION_SRC | COPYENGINE_E_SHARING_VIOLATION_DEST => {
            ERROR_SHARING_VIOLATION
        }
        COPYENGINE_E_DISK_FULL | COPYENGINE_E_DISK_FULL_CLEAN | COPYENGINE_E_REMOVABLE_FULL => {
            ERROR_DISK_FULL
        }
        COPYENGINE_E_PATH_TOO_DEEP_SRC
        | COPYENGINE_E_PATH_TOO_DEEP_DEST
        | COPYENGINE_E_NEWFILE_NAME_TOO_LONG
        | COPYENGINE_E_NEWFOLDER_NAME_TOO_LONG => ERROR_FILENAME_EXCED_RANGE,
        code => match WIN32_ERROR::from_error(&error) {
            Some(ERROR_ACCESS_DENIED) => return AdministratorError::Refused(error.to_string()),
            Some(known) => known,
            None => {
                return io::Error::other(format!(
                    "Windows' file operation failed (0x{:08X}): {}",
                    code.0 as u32,
                    error.message()
                ))
                .into()
            }
        },
    };
    io::Error::from_raw_os_error(known.0 as i32).into()
}

/// RPC_S_SERVER_UNAVAILABLE, RPC_S_CALL_FAILED and RPC_S_CALL_FAILED_DNE.
const RPC_FAILURES: [WIN32_ERROR; 3] = [WIN32_ERROR(1722), WIN32_ERROR(1726), WIN32_ERROR(1727)];

/// The process acting as administrator is gone, or no longer answers.
fn lost(code: HRESULT) -> bool {
    [
        RPC_E_DISCONNECTED,
        RPC_E_SERVER_DIED,
        RPC_E_SERVER_DIED_DNE,
        RPC_E_SERVERFAULT,
    ]
    .contains(&code)
        || RPC_FAILURES.iter().any(|known| known.to_hresult() == code)
}

#[cfg(test)]
#[path = "tests/errors.rs"]
mod tests;
