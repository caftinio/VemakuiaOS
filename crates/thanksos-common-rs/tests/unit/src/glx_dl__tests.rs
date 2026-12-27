// Tests moved from src/glx_dl.rs (module `tests`). Compiled only in test builds.
use super::*;
use libc::{c_char, c_int};

#[test]
fn extensions_are_matched_as_whole_words() {
    let list = "GLX_EXT_swap_control_tear GLX_EXT_texture_from_pixmap ";
    assert!(listed(list, "GLX_EXT_texture_from_pixmap"));
    assert!(!listed(list, "GLX_EXT_swap_control"));
    assert!(!listed("", "GLX_EXT_swap_control"));
}

crate::glx_functions!(Libc {
    strlen = c"strlen" (*const c_char) -> usize;
    abs = c"abs" (c_int) -> c_int;
});

#[test]
fn tables_load_completely_or_not_at_all() {
    let libc_so = Library::open(c"libc.so.6").expect("libc is always there");
    // SAFETY: strlen and abs are the C library's own.
    let t = unsafe { Libc::load(libc_so.finder()) }.expect("both symbols exist");
    // SAFETY: a NUL-terminated literal.
    assert_eq!(unsafe { (t.strlen)(c"thanksos".as_ptr()) }, 8);
    // SAFETY: plain integer function.
    assert_eq!(unsafe { (t.abs)(-7) }, 7);
    let none = |_: &CStr| None;
    // SAFETY: the finder never returns anything.
    assert!(unsafe { Libc::load(none) }.is_none());
    assert!(Library::open(c"libthanksos-does-not-exist.so.9").is_none());
    assert!(libc_so.symbol(c"thanksos_no_such_symbol").is_none());
}

#[test]
fn the_x_and_gl_libraries_are_opened_once() {
    // Same handle every time (or `None` every time on a system without the library).
    let a = Library::x11().map(|l| l.0);
    let b = Library::x11().map(|l| l.0);
    assert_eq!(a, b);
    let a = Library::gl().map(|l| l.0);
    let b = Library::gl().map(|l| l.0);
    assert_eq!(a, b);
}
