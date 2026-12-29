use super::*;

fn raw(code: HRESULT) -> Option<i32> {
    match failure(Error::from_hresult(code)) {
        AdministratorError::Failed(error) => error.raw_os_error(),
        _ => None,
    }
}

#[test]
fn a_declined_prompt_is_not_a_failure() {
    let declined = Error::from_hresult(HRESULT(0x800704C7u32 as i32));
    assert!(matches!(
        not_started(declined),
        AdministratorError::Declined
    ));
    let policy = Error::from_hresult(HRESULT(0x800704ECu32 as i32));
    assert!(matches!(
        not_started(policy),
        AdministratorError::Unavailable(_)
    ));
}

#[test]
fn measured_codes_keep_their_cause() {
    // A file of the system, and the same as a Windows code.
    for refused in [0x8027_0021u32, 0x8007_0005] {
        assert!(matches!(
            failure(Error::from_hresult(HRESULT(refused as i32))),
            AdministratorError::Refused(_)
        ));
    }
    // The elevated process killed while idle, then during a call.
    for lost in [0x8007_06BAu32, 0x8007_06BE] {
        assert!(matches!(
            failure(Error::from_hresult(HRESULT(lost as i32))),
            AdministratorError::Lost(_)
        ));
    }
    assert_eq!(raw(HRESULT(0x8027_0027u32 as i32)), Some(32));
    assert_eq!(raw(HRESULT(0x8027_001Eu32 as i32)), Some(206));
    assert_eq!(raw(HRESULT(0x8027_0029u32 as i32)), Some(183));
    assert_eq!(raw(HRESULT(0x8007_0003u32 as i32)), Some(3));
    assert_eq!(raw(HRESULT(0x8000_4005u32 as i32)), None);
}
