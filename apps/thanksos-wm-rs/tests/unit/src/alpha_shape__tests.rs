// Tests moved from src/alpha_shape.rs (module `tests`). Compiled only in test builds.
use super::*;

/// A `w x h` premultiplied BGRA image from an alpha function (LSB-first byte order).
fn image(w: usize, h: usize, alpha: impl Fn(usize, usize) -> u8) -> Vec<u8> {
    let mut v = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let a = alpha(x, y);
            v.extend_from_slice(&[a / 2, a / 2, a / 2, a]);
        }
    }
    v
}

fn rect(x: i16, y: i16, w: u16, h: u16) -> MaskRect {
    (x, y, w, h)
}

fn area(x: i16, y: i16, width: u16, height: u16) -> Rectangle {
    Rectangle { x, y, width, height }
}

const SCREEN: Rect = Rect { x: 0, y: 0, w: 3840, h: 2160 };
const LIMITS: Limits = Limits { max_side: 2048, screen: SCREEN };

/// A shaper watching `win` (`w x h`) with damage object `damage`.
fn watching(win: Window, damage: u32, w: usize, h: usize) -> AlphaShaper {
    let mut s = AlphaShaper::default();
    s.watches.insert(win, Watch::new(damage, w, h, [true; 2], [0; 2]));
    s
}

/// Read a full `w x h` image of `win` through the same path as a real readback.
fn read(s: &mut AlphaShaper, win: Window, img: &[u8]) {
    let w = s.watches.get_mut(&win).unwrap();
    let (bw, bh) = (w.bits.w, w.bits.h);
    w.bits.update((0, 0, bw, bh), img, bw * 4, 3);
    s.apply(win);
}

fn shape_ops(s: &AlphaShaper) -> Vec<(usize, Option<usize>)> {
    s.ops
        .iter()
        .filter_map(|op| match op {
            Op::Shape { kind, rects, .. } => Some((*kind, rects.as_ref().map(Vec::len))),
            Op::DestroyDamage(_) => None,
        })
        .collect()
}

#[test]
fn a_shadow_margin_becomes_a_hole() {
    // 20x12 popup: 2 px soft shadow (alpha 60) around an opaque body.
    let (w, h) = (20, 12);
    let img = image(w, h, |x, y| if (2..18).contains(&x) && (2..10).contains(&y) { 255 } else { 60 });
    let mut b = AlphaBits::opaque(w, h);
    b.update((0, 0, w, h), &img, w * 4, 3);
    assert!(!b.all_in());
    assert_eq!(b.rects().unwrap(), vec![rect(2, 2, 16, 8)], "one band of identical rows");
}

#[test]
fn transparent_corners_give_banded_rectangles() {
    // 8x6 with the four corner pixels transparent (premultiplied zero).
    let (w, h) = (8, 6);
    let img = image(w, h, |x, y| if (x == 0 || x == 7) && (y == 0 || y == 5) { 0 } else { 255 });
    let mut b = AlphaBits::opaque(w, h);
    b.update((0, 0, w, h), &img, w * 4, 3);
    assert_eq!(
        b.rects().unwrap(),
        vec![rect(1, 0, 6, 1), rect(0, 1, 8, 4), rect(1, 5, 6, 1)]
    );
}

#[test]
fn the_threshold_is_half_alpha_and_msb_servers_read_byte_zero() {
    let (w, h) = (4, 1);
    let lsb = image(w, h, |x, _| [127, 128, 255, 0][x]);
    let mut b = AlphaBits::opaque(w, h);
    b.update((0, 0, w, h), &lsb, w * 4, 3);
    assert_eq!((0..4).map(|x| b.get(x, 0)).collect::<Vec<_>>(), [false, true, true, false]);
    let msb: Vec<u8> = lsb.chunks(4).flat_map(|p| [p[3], p[2], p[1], p[0]]).collect();
    let mut m = AlphaBits::opaque(w, h);
    m.update((0, 0, w, h), &msb, w * 4, 0);
    assert_eq!(m, b);
}

#[test]
fn a_damaged_rectangle_updates_only_its_pixels() {
    let (w, h) = (70, 3);
    let mut b = AlphaBits::opaque(w, h);
    assert!(b.all_in());
    // Clear pixels 64..70 of row 1 (crosses the first 64-bit word) with a padded stride.
    let img = image(6, 1, |_, _| 0);
    let mut padded = img.clone();
    padded.extend_from_slice(&[0xaa; 8]);
    b.update((64, 1, 6, 1), &padded, 32, 3);
    assert!(!b.get(64, 1) && !b.get(69, 1) && b.get(63, 1) && b.get(64, 0));
    assert_eq!(b.rects().unwrap(), vec![rect(0, 0, 70, 1), rect(0, 1, 64, 1), rect(0, 2, 70, 1)]);
    // Back to opaque: no shape needed any more.
    b.update((64, 1, 6, 1), &image(6, 1, |_, _| 255), 24, 3);
    assert!(b.all_in());
    // Out-of-range updates are clipped, never panic.
    b.update((68, 2, 10, 5), &image(10, 5, |_, _| 0), 40, 3);
    assert!(!b.get(69, 2) && b.get(67, 2));
}

#[test]
fn noise_is_too_complex_and_nothing_opaque_is_no_shape_at_all() {
    let (w, h) = (256, 256);
    let img = image(w, h, |x, y| if (x + y) % 2 == 0 { 255 } else { 0 });
    let mut b = AlphaBits::opaque(w, h);
    b.update((0, 0, w, h), &img, w * 4, 3);
    assert!(b.rects().is_none(), "a checkerboard is 32768 rectangles");
    assert_eq!(b.mask(), None);
    let empty = AlphaBits { bits: vec![0; 4], ..AlphaBits::opaque(10, 4) };
    assert_eq!(empty.rects().unwrap(), Vec::<MaskRect>::new());
    assert_eq!(empty.mask(), None, "an empty shape is never sent");
    assert_eq!(AlphaBits::opaque(10, 4).mask(), None, "fully opaque needs none");
}

#[test]
fn only_small_depth32_windows_without_their_own_bounding_shape() {
    assert!(wanted(32, 600, 400, LIMITS, false));
    assert!(!wanted(24, 600, 400, LIMITS, false), "ordinary windows");
    assert!(!wanted(32, 600, 400, LIMITS, true), "the client shaped it itself");
    assert!(!wanted(32, 2049, 100, LIMITS, false), "too long a side");
    assert!(!wanted(32, 3840, 2160, Limits { max_side: 4096, screen: SCREEN }, false), "fullscreen-sized");
    assert!(!wanted(32, 0, 10, LIMITS, false));
}

#[test]
fn the_physical_pixel_cap_holds_at_every_size() {
    assert_eq!(MAX_PIXELS, 262_144);
    assert!(fits(512, 512, LIMITS));
    assert!(fits(2048, 128, LIMITS), "a long thin toast");
    assert!(!fits(513, 512, LIMITS));
    assert!(!fits(1200, 800, LIMITS), "a large menu at 200 %: 1 MiB+ per read");
    assert!(!fits(65535, 65535, LIMITS));
    assert!(!fits(65535, 5, Limits { max_side: i32::MAX, screen: SCREEN }), "the cap alone stops it");
    assert!(!fits(i32::MAX, i32::MAX, Limits { max_side: i32::MAX, screen: Rect::new(0, 0, i32::MAX, 1) }));
}

#[test]
fn a_resize_to_65535_retires_the_watch_without_allocating() {
    let mut s = watching(7, 70, 100, 50);
    read(&mut s, 7, &image(100, 50, |x, _| if x < 90 { 255 } else { 0 }));
    assert_eq!(shape_ops(&s), [(BOUNDING, Some(1)), (INPUT, Some(1))]);
    s.ops.clear();
    s.note_resized(7, 65535, 65535, LIMITS);
    assert!(!s.watches(7), "retired");
    // The WM's shapes come off, the damage object is freed once.
    assert_eq!(
        s.ops,
        [
            Op::Shape { win: 7, kind: BOUNDING, rects: None, watched: false },
            Op::Shape { win: 7, kind: INPUT, rects: None, watched: false },
            Op::DestroyDamage(70),
        ]
    );
    s.ops.clear();
    s.note_resized(7, 65535, 65535, LIMITS);
    assert!(s.ops.is_empty(), "nothing more for a window no longer watched");
}

#[test]
fn a_resize_takes_the_old_mask_off_and_keeps_unread_damage() {
    let mut s = watching(7, 70, 100, 50);
    read(&mut s, 7, &image(100, 50, |x, _| if x < 90 { 255 } else { 0 }));
    s.ops.clear();
    assert!(s.damaged(70, 7, area(80, 10, 30, 30)));
    s.note_resized(7, 120, 40, LIMITS);
    assert_eq!(shape_ops(&s), [(BOUNDING, None), (INPUT, None)], "cleared at once");
    let w = &s.watches[&7];
    assert_eq!((w.bits.w, w.bits.h, w.sent.clone(), w.owned), (120, 40, None, [false; 2]));
    assert_eq!(w.dirty, Some(Rect::new(80, 10, 30, 30)));
    // Fully opaque new content: nothing to send, nothing left on the window.
    s.ops.clear();
    read(&mut s, 7, &image(120, 40, |_, _| 255));
    assert!(s.ops.is_empty());
}

#[test]
fn a_fade_in_never_gets_an_empty_shape() {
    let mut s = watching(7, 70, 40, 20);
    let body = |a: u8| move |x: usize, y: usize| if (4..36).contains(&x) && (4..16).contains(&y) { a } else { 0 };
    // Not painted yet (zeros) and the first fade frames below half alpha: no shape at all.
    for a in [0, 40, 100, 127] {
        read(&mut s, 7, &image(40, 20, body(a)));
        assert!(s.ops.is_empty(), "alpha {a}");
        assert_eq!(s.watches[&7].sent, None);
    }
    read(&mut s, 7, &image(40, 20, body(200)));
    assert_eq!(s.watches[&7].sent, Some(vec![rect(4, 4, 32, 12)]));
    assert_eq!(shape_ops(&s), [(BOUNDING, Some(1)), (INPUT, Some(1))]);
    // Fading out to nothing takes the shape off instead of sending an empty one.
    s.ops.clear();
    read(&mut s, 7, &image(40, 20, body(10)));
    assert_eq!(shape_ops(&s), [(BOUNDING, None), (INPUT, None)]);
    assert_eq!(s.shaped(), 0);
}

#[test]
fn a_client_input_shape_is_left_alone() {
    let mut s = AlphaShaper::default();
    s.watches.insert(7, Watch::new(70, 40, 20, [true, false], [0; 2]));
    read(&mut s, 7, &image(40, 20, |x, _| if x < 30 { 255 } else { 0 }));
    assert_eq!(shape_ops(&s), [(BOUNDING, Some(1))], "only the bounding shape");
    s.ops.clear();
    s.left(7);
    s.retire(7);
    assert_eq!(shape_ops(&s), [(BOUNDING, None)], "only the WM's own shape comes off");
}

#[test]
fn nothing_is_read_before_the_first_damage() {
    let mut s = watching(7, 70, 40, 20);
    let t = Instant::now();
    assert!(s.pick(t).is_empty());
    assert_eq!(s.due(false), None);
    assert!(s.damaged(70, 7, area(0, 0, 40, 20)));
    assert_eq!(s.pick(t), [(7, Rect::new(0, 0, 40, 20))]);
}

#[test]
fn damage_accumulates_and_readbacks_are_paced() {
    let mut s = watching(7, 70, 100, 50);
    assert!(!s.damaged(71, 7, area(0, 0, 1, 1)), "another damage object");
    assert!(!s.damaged(70, 8, area(0, 0, 1, 1)), "another window");
    assert!(s.damaged(70, 7, area(10, 5, 4, 4)));
    assert!(s.damaged(70, 7, area(2, 20, 3, 3)));
    assert_eq!(s.watches[&7].dirty, Some(Rect::new(2, 5, 12, 18)));
    let t = Instant::now();
    assert_eq!(s.due(false), None, "never read yet: flushed at the end of the drain");
    s.watches.get_mut(&7).unwrap().last_read = Some(t);
    assert_eq!(s.due(false), Some(t + MIN_INTERVAL));
    assert_eq!(s.due(true), None, "nothing while a fullscreen game runs");
    assert!(s.pick(t).is_empty(), "too soon after the last read");
    assert_eq!(s.pick(t + MIN_INTERVAL), [(7, Rect::new(2, 5, 12, 18))]);
}

#[test]
fn the_readback_budget_carries_the_rest_to_the_next_drain() {
    let mut s = AlphaShaper::default();
    for win in 1..=3u32 {
        s.watches.insert(win, Watch::new(win + 100, 512, 512, [true; 2], [0; 2]));
        assert!(s.damaged(win + 100, win, area(0, 0, 512, 512)));
    }
    let t = Instant::now();
    assert_eq!(s.pick(t).len(), 1, "one full window per drain");
    assert_eq!(s.due(false), Some(t), "the rest is due right away");
    let next = t + Duration::from_micros(10);
    let second = s.pick(next);
    assert_eq!(second.len(), 1);
    assert!(s.watches.values().filter(|w| w.dirty.is_some()).count() == 1);
    // Read windows wait their interval, the unread one goes first.
    let third = s.pick(next);
    assert_eq!(third.len(), 1);
    assert!(s.pick(next).is_empty() && s.due(false).is_none(), "all read");
}

#[test]
fn enrollment_waits_for_the_end_of_a_fullscreen_game() {
    let mut s = AlphaShaper::default();
    assert!(!s.note_mapped(7, true), "no questions to the server while a game runs");
    assert!(!s.note_mapped(7, true));
    assert_eq!(s.deferred(), 1);
    assert_eq!(s.due(true), None);
    assert!(s.due(false).is_some(), "due as soon as the game ends");
    // Unmapped before the game ended: forgotten.
    s.left(7);
    assert_eq!(s.deferred(), 0);
    for win in 0..(MAX_DEFERRED as u32 + 10) {
        s.note_mapped(win, true);
    }
    assert_eq!(s.deferred(), MAX_DEFERRED, "bounded");
    assert!(s.note_mapped(500, false));
}

#[test]
fn a_reused_popup_loses_its_mask_and_is_watched_again() {
    let mut s = watching(7, 70, 40, 20);
    read(&mut s, 7, &image(40, 20, |x, _| if x < 30 { 255 } else { 0 }));
    s.ops.clear();
    // Unmapped and mapped again in one drain.
    s.left(7);
    assert!(s.note_mapped(7, false), "enrolled anew");
    assert!(!s.watches(7));
    assert_eq!(shape_ops(&s), [(BOUNDING, None), (INPUT, None)]);
    assert_eq!(s.ops.last(), Some(&Op::DestroyDamage(70)));
    // Unmapped and destroyed in one drain: the server freed everything, nothing is sent.
    let mut s = watching(8, 80, 40, 20);
    read(&mut s, 8, &image(40, 20, |x, _| if x < 30 { 255 } else { 0 }));
    s.ops.clear();
    s.left(8);
    s.destroyed(8);
    assert!(s.leaving.is_empty() && s.ops.is_empty() && !s.watches(8));
}

#[test]
fn own_shape_echoes_are_told_from_client_changes() {
    let mut s = watching(7, 70, 40, 20);
    s.watches.get_mut(&7).unwrap().echo = [VecDeque::from([10, 12]), VecDeque::from([11])];
    s.watches.get_mut(&7).unwrap().owned = [true; 2];
    s.shape_changed(7, SK::BOUNDING, 10);
    s.shape_changed(7, SK::INPUT, 11);
    assert!(s.watches(7) && s.watches[&7].shapes == [true; 2], "our own changes");
    // The client sets its own input shape (after our 11 was seen, before 12 was processed).
    s.shape_changed(7, SK::INPUT, 11);
    assert_eq!((s.watches[&7].shapes, s.watches[&7].owned), ([true, false], [true, false]));
    // Echo 12 never came (failed); a later client bounding shape retires the watch.
    s.shape_changed(7, SK::BOUNDING, 14);
    assert!(!s.watches(7));
    assert_eq!(s.ops, [Op::DestroyDamage(70)], "neither shape is the WM's any more");
    // Before the enrollment questions: already seen, ignored.
    let mut s = AlphaShaper::default();
    s.watches.insert(9, Watch::new(90, 40, 20, [true; 2], [65530, 65531]));
    s.shape_changed(9, SK::BOUNDING, 65529);
    assert!(s.watches(9));
    s.shape_changed(9, SK::BOUNDING, 3);
    assert!(!s.watches(9), "sequence numbers wrap");
}
