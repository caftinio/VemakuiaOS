// Tests moved from src/x11.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::cell::Cell;

struct MockGrabBackend {
    kbd_grabbed: Cell<bool>,
    kbd_ungrab_count: Cell<u32>,
    ptr_grabbed: Cell<bool>,
    ptr_ungrab_count: Cell<u32>,
    fail_grab: bool,
}

impl MockGrabBackend {
    fn new(fail_grab: bool) -> Self {
        Self {
            kbd_grabbed: Cell::new(false),
            kbd_ungrab_count: Cell::new(0),
            ptr_grabbed: Cell::new(false),
            ptr_ungrab_count: Cell::new(0),
            fail_grab,
        }
    }
}

impl X11GrabBackend for MockGrabBackend {
    type Error = ();

    fn grab_keyboard_raw(&self, _w: Window, _oe: bool) -> Result<GrabStatus, Self::Error> {
        if self.fail_grab {
            return Ok(GrabStatus::ALREADY_GRABBED);
        }
        self.kbd_grabbed.set(true);
        Ok(GrabStatus::SUCCESS)
    }

    fn ungrab_keyboard_raw(&self) -> Result<(), Self::Error> {
        self.kbd_grabbed.set(false);
        self.kbd_ungrab_count.set(self.kbd_ungrab_count.get() + 1);
        Ok(())
    }

    fn grab_pointer_raw(
        &self,
        _w: Window,
        _oe: bool,
        _m: EventMask,
    ) -> Result<GrabStatus, Self::Error> {
        if self.fail_grab {
            return Ok(GrabStatus::ALREADY_GRABBED);
        }
        self.ptr_grabbed.set(true);
        Ok(GrabStatus::SUCCESS)
    }

    fn ungrab_pointer_raw(&self) -> Result<(), Self::Error> {
        self.ptr_grabbed.set(false);
        self.ptr_ungrab_count.set(self.ptr_ungrab_count.get() + 1);
        Ok(())
    }
}

#[test]
fn test_raii_keyboard_and_pointer_guards_drop_cleanly() {
    let mock = MockGrabBackend::new(false);
    {
        let _kg = KeyboardGrabGuard::acquire(&mock, 1, false).unwrap().unwrap();
        let _pg = PointerGrabGuard::acquire(&mock, 1, false, EventMask::BUTTON_PRESS)
            .unwrap()
            .unwrap();
        assert!(mock.kbd_grabbed.get());
        assert!(mock.ptr_grabbed.get());
    }
    assert!(!mock.kbd_grabbed.get());
    assert!(!mock.ptr_grabbed.get());
    assert_eq!(mock.kbd_ungrab_count.get(), 1);
    assert_eq!(mock.ptr_ungrab_count.get(), 1);
}

#[test]
fn test_raii_grab_guard_ungrabs_on_panic() {
    let mock = MockGrabBackend::new(false);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _kg = KeyboardGrabGuard::acquire(&mock, 1, false).unwrap().unwrap();
        assert!(mock.kbd_grabbed.get());
        panic!("simulated panic while holding grab");
    }));
    assert!(res.is_err());
    assert!(!mock.kbd_grabbed.get());
    assert_eq!(mock.kbd_ungrab_count.get(), 1);
}

#[test]
fn test_raii_grab_guard_returns_none_when_refused() {
    let mock = MockGrabBackend::new(true);
    assert!(KeyboardGrabGuard::acquire(&mock, 1, false).unwrap().is_none());
    assert!(PointerGrabGuard::acquire(&mock, 1, false, EventMask::NO_EVENT)
        .unwrap()
        .is_none());
    assert_eq!(mock.kbd_ungrab_count.get(), 0);
    assert_eq!(mock.ptr_ungrab_count.get(), 0);
}

#[test]
fn test_scale_number_parser() {
    assert_eq!(parse_first_scale_number("2"), Some(2.0));
    assert_eq!(parse_first_scale_number("HDMI-0=2;DP-1=1.5"), Some(2.0));
    assert_eq!(parse_first_scale_number("1.5"), Some(1.5));
    assert_eq!(parse_first_scale_number("bad"), None);
}
