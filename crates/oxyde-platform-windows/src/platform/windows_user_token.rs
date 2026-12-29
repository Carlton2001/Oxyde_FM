//! Queries against the current process token.
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{
    EqualSid, GetTokenInformation, TokenElevationType, TokenElevationTypeLimited, TokenLinkedToken,
    TokenUser, TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_LINKED_TOKEN, TOKEN_QUERY,
    TOKEN_USER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// What this process's token says of `class`, in a buffer aligned for its structure.
pub(super) fn token_information(class: TOKEN_INFORMATION_CLASS) -> Option<Vec<u64>> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let read = information(token, class);
        let _ = CloseHandle(token);
        read
    }
}

/// # Safety
/// `token` is open for queries.
unsafe fn information(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Option<Vec<u64>> {
    let mut size = 0u32;
    let _ = GetTokenInformation(token, class, None, 0, &mut size);
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    let read = GetTokenInformation(
        token,
        class,
        Some(buffer.as_mut_ptr().cast()),
        size,
        &mut size,
    );
    read.ok().map(|()| buffer)
}

/// Whether this user is an administrator whose rights are held back until they agree, under
/// their own account.
pub(super) fn unlocks_itself() -> bool {
    let limited = token_information(TokenElevationType).is_some_and(|kind| unsafe {
        *kind.as_ptr().cast::<TOKEN_ELEVATION_TYPE>() == TokenElevationTypeLimited
    });
    if !limited {
        return false;
    }
    let (Some(own), Some(full)) = (
        token_information(TokenUser),
        token_information(TokenLinkedToken),
    ) else {
        return false;
    };
    unsafe {
        let full = (*full.as_ptr().cast::<TOKEN_LINKED_TOKEN>()).LinkedToken;
        let user = information(full, TokenUser);
        let _ = CloseHandle(full);
        user.is_some_and(|user| {
            let sid = |user: &[u64]| (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            EqualSid(sid(&own), sid(&user)).is_ok()
        })
    }
}

pub(super) fn current_user_sid() -> Option<String> {
    let user = token_information(TokenUser)?;
    unsafe {
        let mut text = PWSTR::null();
        ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text).ok()?;
        let user = text.to_string();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        user.ok()
    }
}
