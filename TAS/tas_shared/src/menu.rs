use std::sync::atomic::Ordering;

use crate::state::{
    load_u8, with_seqlock, TasSharedState, TAS_MENU_CMD_ACTIVATE, TAS_MENU_CMD_DOWN,
    TAS_MENU_CMD_FOCUS, TAS_MENU_CMD_LEFT, TAS_MENU_CMD_RIGHT, TAS_MENU_CMD_TARGET_MAX,
    TAS_MENU_CMD_TRIGGER, TAS_MENU_CMD_UP, TAS_MENU_DOC_MAX, TAS_MENU_RESULT_BAD_KIND,
    TAS_MENU_RESULT_DISABLED, TAS_MENU_RESULT_EXPIRED, TAS_MENU_RESULT_FAULT,
    TAS_MENU_RESULT_NOT_FOCUSABLE, TAS_MENU_RESULT_NOT_FOUND, TAS_MENU_RESULT_NO_MENU,
    TAS_MENU_RESULT_OK, TAS_MENU_RESULT_STALE_PAGE, TAS_MENU_SCREEN_MAX,
};

pub fn menu_doc(state: &TasSharedState) -> Option<String> {
    let bytes = with_seqlock(&state.menu_seq, || {
        let mut v = Vec::new();
        for i in 0..TAS_MENU_DOC_MAX {
            let b = unsafe { load_u8(&state.menu_doc[i]) };
            if b == 0 {
                break;
            }
            v.push(b);
        }
        v
    })?;
    if bytes.is_empty() || bytes.iter().any(|&c| !(0x20..0x7f).contains(&c)) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn menu_command_kind(name: &str) -> Option<u32> {
    match name {
        "activate" => Some(TAS_MENU_CMD_ACTIVATE),
        "focus" => Some(TAS_MENU_CMD_FOCUS),
        "up" => Some(TAS_MENU_CMD_UP),
        "down" => Some(TAS_MENU_CMD_DOWN),
        "left" => Some(TAS_MENU_CMD_LEFT),
        "right" => Some(TAS_MENU_CMD_RIGHT),
        "trigger" => Some(TAS_MENU_CMD_TRIGGER),
        _ => None,
    }
}

pub fn menu_command_needs_target(kind: u32) -> bool {
    kind == TAS_MENU_CMD_ACTIVATE || kind == TAS_MENU_CMD_FOCUS
}

pub fn menu_result_name(result: u32) -> &'static str {
    match result {
        TAS_MENU_RESULT_OK => "ok",
        TAS_MENU_RESULT_NO_MENU => "no menu",
        TAS_MENU_RESULT_NOT_FOUND => "not found",
        TAS_MENU_RESULT_DISABLED => "disabled",
        TAS_MENU_RESULT_BAD_KIND => "bad kind",
        TAS_MENU_RESULT_FAULT => "fault",
        TAS_MENU_RESULT_NOT_FOCUSABLE => "not focusable",
        TAS_MENU_RESULT_STALE_PAGE => "stale page",
        TAS_MENU_RESULT_EXPIRED => "expired",
        _ => "unknown",
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum MenuSubmitError {
    Busy,
}

pub fn menu_command_submit(
    state: &mut TasSharedState,
    kind: u32,
    target: &str,
    screen: &str,
) -> Result<u32, MenuSubmitError> {
    let cur = state.menu_cmd_seq.load(Ordering::Acquire);
    if state.menu_cmd_ack.load(Ordering::Acquire) != cur {
        return Err(MenuSubmitError::Busy);
    }
    let mut tbuf = [0u8; TAS_MENU_CMD_TARGET_MAX];
    let n = target.len().min(TAS_MENU_CMD_TARGET_MAX - 1);
    tbuf[..n].copy_from_slice(&target.as_bytes()[..n]);
    let mut sbuf = [0u8; TAS_MENU_SCREEN_MAX];
    let m = screen.len().min(TAS_MENU_SCREEN_MAX - 1);
    sbuf[..m].copy_from_slice(&screen.as_bytes()[..m]);
    unsafe {
        std::ptr::write_volatile(
            &mut state.menu_cmd_target as *mut [u8; TAS_MENU_CMD_TARGET_MAX],
            tbuf,
        );
        std::ptr::write_volatile(
            &mut state.menu_cmd_screen as *mut [u8; TAS_MENU_SCREEN_MAX],
            sbuf,
        );
        std::ptr::write_volatile(&mut state.menu_cmd_kind as *mut u32, kind);
    }
    let seq = cur.wrapping_add(1);
    state.menu_cmd_seq.store(seq, Ordering::Release);
    Ok(seq)
}

pub fn menu_command_result(state: &TasSharedState, seq: u32) -> Option<u32> {
    if state.menu_cmd_ack.load(Ordering::Acquire) != seq {
        return None;
    }
    Some(unsafe { std::ptr::read_volatile(&state.menu_cmd_result) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::zeroed_boxed;

    fn put_menu_doc(s: &mut TasSharedState, doc: &[u8], seq: u32) {
        s.menu_doc = [0u8; TAS_MENU_DOC_MAX];
        s.menu_doc[..doc.len()].copy_from_slice(doc);
        s.menu_seq.store(seq, Ordering::Relaxed);
    }

    #[test]
    fn menu_doc_reads_the_published_json() {
        let mut s = zeroed_boxed();
        let sample = concat!(
            r#"{"screen":"ID_ARCADE_MENU","sel":2,"items":["#,
            r#"{"label":"Time Attack","id":"ID_ARCADE_TIME_ATTACK_SEQUENCE","en":true,"vis":true},"#,
            r#"{"label":"Pipe","id":"ID_ARCADE_HALF_PIPE_SEQUENCE","en":true,"vis":true}]}"#
        );
        put_menu_doc(&mut s, sample.as_bytes(), 2);
        assert_eq!(menu_doc(&s).as_deref(), Some(sample));
    }

    #[test]
    fn menu_doc_empty_is_none() {
        let s = zeroed_boxed();
        assert_eq!(menu_doc(&s), None);
    }

    #[test]
    fn menu_doc_odd_seq_is_none() {
        let mut s = zeroed_boxed();
        put_menu_doc(
            &mut s,
            br#"{"screen":"ID_MAIN_MENU","sel":0,"items":[]}"#,
            3,
        );
        assert_eq!(menu_doc(&s), None);
    }

    #[test]
    fn menu_doc_rejects_non_printable() {
        let mut s = zeroed_boxed();
        put_menu_doc(&mut s, b"{\"screen\":\"ID_MAIN\x01MENU\"}", 2);
        assert_eq!(menu_doc(&s), None);
    }

    #[test]
    fn menu_command_round_trip() {
        let mut s = zeroed_boxed();
        let seq = menu_command_submit(
            &mut s,
            TAS_MENU_CMD_ACTIVATE,
            "ID_ARCADE_MENU",
            "ID_MAIN_MENU",
        )
        .unwrap();
        assert_eq!(seq, 1);
        assert_eq!(s.menu_cmd_kind, TAS_MENU_CMD_ACTIVATE);
        assert_eq!(&s.menu_cmd_target[..15], b"ID_ARCADE_MENU\0");
        assert_eq!(&s.menu_cmd_screen[..13], b"ID_MAIN_MENU\0");
        assert_eq!(menu_command_result(&s, seq), None, "pending until acked");
        assert_eq!(
            menu_command_submit(&mut s, TAS_MENU_CMD_DOWN, "", ""),
            Err(MenuSubmitError::Busy),
            "one outstanding command at a time"
        );
        assert_eq!(
            s.menu_cmd_kind, TAS_MENU_CMD_ACTIVATE,
            "a refused submission writes nothing"
        );
        s.menu_cmd_result = TAS_MENU_RESULT_NOT_FOUND;
        s.menu_cmd_ack.store(seq, Ordering::Release);
        assert_eq!(
            menu_command_result(&s, seq),
            Some(TAS_MENU_RESULT_NOT_FOUND)
        );
        let seq2 = menu_command_submit(&mut s, TAS_MENU_CMD_DOWN, "", "").unwrap();
        assert_eq!(seq2, 2);
        assert_eq!(menu_command_result(&s, seq2), None);
        assert_eq!(s.menu_cmd_target[0], 0, "an empty target clears the buffer");
        assert_eq!(
            s.menu_cmd_screen[0], 0,
            "an empty page id clears the buffer (= unchecked)"
        );
    }

    #[test]
    fn menu_command_target_is_bounded() {
        let mut s = zeroed_boxed();
        let long = "X".repeat(200);
        menu_command_submit(&mut s, TAS_MENU_CMD_FOCUS, &long, &long).unwrap();
        assert_eq!(s.menu_cmd_screen[TAS_MENU_SCREEN_MAX - 1], 0);
        assert_eq!(s.menu_cmd_target[TAS_MENU_CMD_TARGET_MAX - 1], 0);
        assert!(s.menu_cmd_target[..TAS_MENU_CMD_TARGET_MAX - 1]
            .iter()
            .all(|&b| b == b'X'));
    }

    #[test]
    fn menu_command_kinds_and_names() {
        assert_eq!(menu_command_kind("activate"), Some(TAS_MENU_CMD_ACTIVATE));
        assert_eq!(menu_command_kind("down"), Some(TAS_MENU_CMD_DOWN));
        assert_eq!(menu_command_kind("jump"), None);
        assert!(menu_command_needs_target(TAS_MENU_CMD_ACTIVATE));
        assert!(menu_command_needs_target(TAS_MENU_CMD_FOCUS));
        assert!(!menu_command_needs_target(TAS_MENU_CMD_UP));
        assert_eq!(menu_result_name(TAS_MENU_RESULT_OK), "ok");
        assert_eq!(menu_result_name(TAS_MENU_RESULT_NOT_FOUND), "not found");
        assert_eq!(
            menu_result_name(TAS_MENU_RESULT_NOT_FOCUSABLE),
            "not focusable"
        );
        assert_eq!(menu_result_name(TAS_MENU_RESULT_STALE_PAGE), "stale page");
        assert_eq!(menu_result_name(TAS_MENU_RESULT_EXPIRED), "expired");
        assert_eq!(menu_result_name(99), "unknown");
    }
}
