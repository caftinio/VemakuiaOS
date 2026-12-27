// Tests moved from src/dialogs_ui.rs (module `tests`). Compiled only in test builds.
use super::{ms_until, try_recv_or_lost};
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn dead_worker_ends_the_wait_instead_of_polling_forever() {
    let (tx, rx) = mpsc::channel::<Result<u8, String>>();
    assert!(try_recv_or_lost(&rx).is_none());
    tx.send(Ok(7)).unwrap();
    assert_eq!(try_recv_or_lost(&rx), Some(Ok(7)));
    drop(tx);
    assert!(matches!(try_recv_or_lost(&rx), Some(Err(_))));
}

#[test]
fn bt_poll_wait_is_never_zero_or_negative() {
    let sec = Duration::from_secs(1);
    assert_eq!(ms_until(sec, Duration::ZERO), 1000);
    assert_eq!(ms_until(sec, Duration::from_millis(400)), 600);
    assert_eq!(ms_until(sec, Duration::from_secs(5)), 1);
}

use super::*;

#[test]
fn printer_fields_keep_ascii_and_drop_cyrillic() {
    for ch in ['a', 'Z', '0', ':', '/', '.', '_', '-', ' '] {
        assert!(ascii_field_char(&ch), "{ch:?}");
    }
    for ch in ['в', 'ї', 'Ґ', '№', '\t'] {
        assert!(!ascii_field_char(&ch), "{ch:?}");
    }
}
