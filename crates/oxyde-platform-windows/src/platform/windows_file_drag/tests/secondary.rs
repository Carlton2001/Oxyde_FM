//! A drag held with the secondary button drops at its release and the primary one cancels it.
use super::*;

#[test]
fn the_buttons_swap_roles_in_a_secondary_drag() {
    let owner = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("Oxyde secondary drag test"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap();
    let query = |secondary, keys| {
        let source: IDropSource = Source {
            feedback: Rc::new(RefCell::new(Box::new(|_: FileDragFeedback| {}))),
            owner,
            preview_dismissed: Cell::new(false),
            secondary,
            effect: Cell::new(DROPEFFECT_NONE),
            promised: None,
            writing: Cell::new(false),
        }
        .into();
        unsafe { source.QueryContinueDrag(false, keys) }
    };
    assert_eq!(query(true, MK_RBUTTON), S_OK);
    assert_eq!(query(true, MODIFIERKEYS_FLAGS(0)), DRAGDROP_S_DROP);
    assert_eq!(query(true, MK_RBUTTON | MK_LBUTTON), DRAGDROP_S_CANCEL);
    assert_eq!(query(false, MK_LBUTTON), S_OK);
    assert_eq!(query(false, MODIFIERKEYS_FLAGS(0)), DRAGDROP_S_DROP);
    assert_eq!(query(false, MK_LBUTTON | MK_RBUTTON), DRAGDROP_S_CANCEL);
    let _ = unsafe { DestroyWindow(owner) };
}
