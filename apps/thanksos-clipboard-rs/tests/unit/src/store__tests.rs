// Tests moved from src/store.rs (module `tests`). Compiled only in test builds.
use super::*;

fn make_png(w: u32, h: u32, r: u8, g: u8, b: u8) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut wtr = enc.write_header().expect("png header");
        let mut px = vec![0u8; (w as usize) * (h as usize) * 4];
        for c in px.as_chunks_mut::<4>().0 {
            c[0] = r;
            c[1] = g;
            c[2] = b;
            c[3] = 255;
        }
        wtr.write_image_data(&px).expect("png data");
    }
    buf
}

#[test]
fn test_store_text_image_files_clear_and_restore() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-store-ut-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 5, 10, 16);

    assert!(st.add_text("Hello world"));
    assert!(st.add_text("Привіт Київ — є і ї ґ"));
    assert!(st.add_text("Hello world")); // dedup moves to top
    assert_eq!(st.items.len(), 2);
    assert_eq!(st.items[0].preview, "Hello world");

    let png = make_png(800, 400, 43, 157, 244);
    assert!(st.add_image_png(&png));
    assert_eq!(st.items[0].kind, ItemKind::Image);
    assert_eq!(st.items[0].w, 800);
    assert_eq!(st.items[0].h, 400);
    assert_eq!(st.items[0].preview, "800 x 400");
    assert_eq!(st.items[0].thumb, "thumb.png");
    let tp = st.thumb_path(&st.items[0]).expect("thumb path");
    assert!(tp.is_file());
    let (tw, th) = png_dimensions(&fs::read(&tp).expect("read thumb")).expect("dims");
    assert!(tw <= THUMB_MAX_W && th <= THUMB_MAX_H);

    let uris = b"file:///tmp/my%20doc.pdf\nfile:///tmp/notes.txt\n";
    assert!(st.add_files(uris, true, Vec::new()));
    assert_eq!(st.items[0].kind, ItemKind::Files);
    assert!(st.items[0].cut);
    assert_eq!(st.items[0].files, vec!["/tmp/my doc.pdf", "/tmp/notes.txt"]);

    // Pin newest item, clear unpinned -> pinned stays, cleared is restorable!
    assert!(st.pin_index(0, true).is_ok());
    assert_eq!(st.clear_unpinned(), 3);
    assert_eq!(st.items.len(), 1);
    assert!(st.is_restorable());
    assert_eq!(st.restore_cleared(), 3);
    assert_eq!(st.items.len(), 4);

    // Reload from disk verifies 100% compatibility
    let st2 = ClipStore::open(dir.clone(), 5, 10, 16);
    assert_eq!(st2.items.len(), 4);
    assert!(st2.items.iter().any(|i| i.kind == ItemKind::Image && i.w == 800));
    assert!(st2.items.iter().any(|i| i.kind == ItemKind::Files && i.cut));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_corrupt_index_recovers_from_bak() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-store-bak-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 5, 10, 16);
    assert!(st.add_text("First item"));
    assert!(st.add_text("Second item"));
    // Corrupt index.json -> load recovers from .bak
    fs::write(dir.join("index.json"), b"{not json").expect("corrupt write");
    let st2 = ClipStore::open(dir.clone(), 5, 10, 16);
    assert_eq!(st2.recovered, "backup");
    assert!(!st2.items.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_same_content_again_keeps_the_newest_formats() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-store-renew-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 5, 10, 64);
    assert!(st.add_text("abc"));
    assert!(st.add_text_with("abc", vec![("text/html".into(), b"<b>abc</b>".to_vec())]));
    assert_eq!(st.items.len(), 1);
    let st2 = ClipStore::open(dir.clone(), 5, 10, 64);
    let fmts = st2.read_formats(&st2.items[0]);
    assert_eq!(
        fmts,
        vec![
            ("text/plain".to_string(), b"abc".to_vec()),
            ("text/html".to_string(), b"<b>abc</b>".to_vec()),
        ]
    );
    // The replaced file is gone.
    let left = fs::read_dir(st2.item_dir(&st2.items[0].id).expect("dir")).expect("read").count();
    assert_eq!(left, 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pictures_differing_in_one_pixel_are_two_items() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-store-pix-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 5, 10, 64);
    let (w, h) = (2000u32, 1000u32);
    let shot = |v: u8| {
        let mut px = vec![200u8; (w * h * 4) as usize];
        px[4 * 777] = v;
        let mut buf = Vec::new();
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().expect("header");
        wr.write_image_data(&px).expect("data");
        drop(wr);
        buf
    };
    assert!(st.add_image_png(&shot(200)));
    assert!(st.add_image_png(&shot(201)));
    assert_eq!(st.items.len(), 2);
    assert_eq!(st.read_formats(&st.items[0])[0].1, shot(201));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_spare_picture_formats_live_only_on_the_newest_item() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-store-spare-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 5, 10, 64);
    let png = make_png(40, 30, 1, 2, 3);
    let mut bmp = b"BM".to_vec();
    bmp.extend([0u8; 12]);
    for v in [40u32, 40, (-30i32) as u32] {
        bmp.extend(v.to_le_bytes());
    }
    assert!(st.add_image(
        vec![("image/png".into(), png.clone()), ("image/bmp".into(), bmp.clone())],
        vec![("text/html".into(), b"<img>".to_vec())],
    ));
    assert_eq!(st.items[0].formats.len(), 3);
    assert!(st.add_text("next"));
    let pic = &st.items[1];
    let mimes: Vec<&str> = pic.formats.iter().map(|(m, _, _)| m.as_str()).collect();
    assert_eq!(mimes, ["image/png", "text/html"]);
    assert_eq!(pic.size, png.len() + 5);
    assert_eq!(st.read_formats(pic)[0].1, png);
    // Still complete after a reload.
    assert_eq!(ClipStore::open(dir.clone(), 5, 10, 64).items.len(), 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_image_dimensions_and_caps() {
    assert_eq!(image_dimensions(&make_png(12, 34, 0, 0, 0)), Some((12, 34)));
    assert_eq!(
        image_dimensions(b"\xff\xd8\xff\xe0\x00\x04ab\xff\xc2\x00\x11\x08\x00\x05\x00\x09"),
        Some((9, 5))
    );
    assert_eq!(
        image_dimensions(b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f\x8f\xc1\x4a\x00"),
        Some((400, 300))
    );
    for bad in [&b""[..], b"BM", b"\xff\xd8", b"\xff\xd8\xff", b"RIFF", b"hello world, no picture"] {
        assert_eq!(image_dimensions(bad), None, "{bad:?}");
    }

    let dir = env::temp_dir().join(format!("thanksos-rust-lab-store-cap-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 5, 10, 256);
    let mut huge = make_png(4, 4, 9, 9, 9);
    huge.resize(IMAGE_CAP, 0);
    assert!(st.add_image_png(&huge), "64 MB is accepted");
    huge.push(0);
    assert!(!st.add_image_png(&huge), "more is not");
    assert!(!st.add_image_png(b"not a picture at all, just text"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cleared_pruning_restore_window_persistence_bak_and_permissions() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-store-sec-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 10, 10, 64);

    // 1. Add secret + keep item, verify 0600 permissions on store files
    assert!(st.add_text("secret-to-delete"));
    assert!(st.add_text("keep-me"));
    assert!(st.add_image_png(&make_png(16, 16, 1, 2, 3)));
    for p in [dir.join("index.json"), dir.join("index.json.bak")] {
        let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{p:?} mode {mode:o}");
    }
    for it in &st.items {
        let idir = st.item_dir(&it.id).unwrap();
        for ent in fs::read_dir(idir).unwrap().flatten() {
            let mode = ent.metadata().unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{:?} mode {mode:o}", ent.path());
        }
    }

    // 2. Delete updates index.json AND index.json.bak immediately (secret is purged from .bak too)
    let del_idx = st
        .items
        .iter()
        .position(|i| i.preview == "secret-to-delete")
        .unwrap();
    st.delete_index(del_idx);
    let bak_txt = fs::read_to_string(dir.join("index.json.bak")).unwrap();
    assert!(
        !bak_txt.contains("secret-to-delete"),
        "deleted item leaked into index.json.bak: {bak_txt}"
    );

    // 3. Clear creates 0600 items.json & refreshes index.json.bak immediately
    assert!(st.pin_index(0, true).is_ok()); // pin image
    assert_eq!(st.clear_unpinned(), 1);
    let bak_after_clear = fs::read_to_string(dir.join("index.json.bak")).unwrap();
    assert!(!bak_after_clear.contains("keep-me"));
    let batches = st.cleared_batches();
    assert_eq!(batches.len(), 1);
    let bmode = fs::metadata(batches[0].path.join("items.json"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(bmode, 0o600);

    // 4. Expired cleared batch (> 1h) cannot be restored AND is pruned on open()
    assert!((CLEARED_DAYS * 86400.0 - RESTORE_WINDOW_SECS).abs() < 1e-6);
    let old_json = batches[0].path.join("items.json");
    let mut doc: Value = serde_json::from_str(&fs::read_to_string(&old_json).unwrap()).unwrap();
    doc["cleared"] = json!(now_secs_f64() - RESTORE_WINDOW_SECS - 120.0);
    write_private_bytes(&old_json, &serde_json::to_vec(&doc).unwrap()).unwrap();
    assert!(!st.is_restorable());
    assert_eq!(st.restore_cleared(), 0);
    assert!(st.cleared_batches().is_empty());

    // Add another aged batch on disk and verify ClipStore::open() prunes it
    assert!(st.add_text("temp-item"));
    assert_eq!(st.clear_unpinned(), 1);
    let b2 = &st.cleared_batches()[0];
    let j2 = b2.path.join("items.json");
    let mut doc2: Value = serde_json::from_str(&fs::read_to_string(&j2).unwrap()).unwrap();
    doc2["cleared"] = json!(now_secs_f64() - RESTORE_WINDOW_SECS - 30.0);
    write_private_bytes(&j2, &serde_json::to_vec(&doc2).unwrap()).unwrap();
    let mut st_reopen = ClipStore::open(dir.clone(), 10, 10, 64);
    assert!(st_reopen.cleared_batches().is_empty(), "open() must prune stale cleared/");

    // 5. delete_unpinned_outright drops unpinned items + cleared/ without backup copies
    assert!(st_reopen.add_text("ephemeral-secret"));
    assert_eq!(st_reopen.delete_unpinned_outright(), 1);
    assert_eq!(st_reopen.items.len(), 1); // only pinned image stays
    assert!(!dir.join("cleared").exists());
    assert!(!fs::read_to_string(dir.join("index.json.bak"))
        .unwrap()
        .contains("ephemeral-secret"));

    // 6. Pinned items are protected from unconfirmed delete_index; confirmed delete removes them
    assert!(
        !st_reopen.delete_index(0),
        "pinned item must not be deleted without confirmation"
    );
    assert_eq!(st_reopen.items.len(), 1);
    assert!(st_reopen.delete_index_confirmed(0));
    assert!(st_reopen.items.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn persistence_false_keeps_unpinned_items_strictly_in_ram() {
    let dir = env::temp_dir().join(format!("thanksos-clip-ramonly-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 10, 10, 64);
    st.set_persist_unpinned(false);

    assert!(st.add_text("ram-only-secret-123"));
    assert_eq!(st.items.len(), 1);
    assert_eq!(st.read_plain_text(&st.items[0]).as_deref(), Some("ram-only-secret-123"));
    // Zero unpinned data/<id> or index.json entries on disk!
    let data_entries = fs::read_dir(dir.join("data")).unwrap().count();
    assert_eq!(data_entries, 0, "unpinned items must never be written to data/");
    if let Ok(raw) = fs::read_to_string(dir.join("index.json")) {
        assert!(!raw.contains("ram-only-secret-123"));
    }

    // clear_unpinned must NOT create cleared/ when persistence is false.
    assert_eq!(st.clear_unpinned(), 1);
    assert!(!dir.join("cleared").exists());

    // Pinning materializes the item onto disk; unpinning removes it from disk again.
    assert!(st.add_text("pin-me-secret"));
    st.pin_index(0, true).unwrap();
    assert_eq!(fs::read_dir(dir.join("data")).unwrap().count(), 1);
    assert!(fs::read_to_string(dir.join("index.json"))
        .unwrap()
        .contains("pin-me-secret"));

    st.pin_index(0, false).unwrap();
    assert_eq!(fs::read_dir(dir.join("data")).unwrap().count(), 0);
    assert!(!fs::read_to_string(dir.join("index.json"))
        .unwrap()
        .contains("pin-me-secret"));
    assert_eq!(st.read_plain_text(&st.items[0]).as_deref(), Some("pin-me-secret"));

    let _ = fs::remove_dir_all(&dir);
}

/// Largest single allocation made on the current thread while `f` runs.
mod alloc_probe {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static LARGEST: Cell<usize> = const { Cell::new(0) };
    }

    struct Probe;

    fn note(n: usize) {
        let _ = LARGEST.try_with(|c| {
            if n > c.get() {
                c.set(n);
            }
        });
    }

    // SAFETY: every call is passed straight to the system allocator.
    unsafe impl GlobalAlloc for Probe {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            note(l.size());
            unsafe { System.alloc(l) }
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            note(l.size());
            unsafe { System.alloc_zeroed(l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
            note(new);
            unsafe { System.realloc(p, l, new) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) }
        }
    }

    #[global_allocator]
    static GLOBAL: Probe = Probe;

    pub fn largest_during<T>(f: impl FnOnce() -> T) -> (T, usize) {
        LARGEST.with(|c| c.set(0));
        let out = f();
        (out, LARGEST.with(Cell::get))
    }
}

/// A valid 1-bit grayscale PNG of `w x h` zero pixels: tiny on disk, huge once decoded.
fn bomb_png(w: u32, h: u32) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::One);
        enc.set_compression(png::Compression::Best);
        let mut wtr = enc.write_header().expect("png header");
        let mut stream = wtr.stream_writer().expect("stream");
        let row = vec![0u8; w.div_ceil(8) as usize];
        for _ in 0..h {
            stream.write_all(&row).expect("row");
        }
        stream.finish().expect("finish");
    }
    buf
}

/// Signature plus an `IHDR` chunk (the CRC is not looked at before decoding).
fn ihdr(w: u32, h: u32, depth: u8, color: u8) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend_from_slice(&13u32.to_be_bytes());
    b.extend_from_slice(b"IHDR");
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&[depth, color, 0, 0, 0]);
    b.extend_from_slice(&[0; 4]);
    b
}

#[test]
fn test_decompression_bomb_is_rejected_before_any_large_allocation() {
    let bomb = bomb_png(16384, 16384);
    assert!(bomb.len() < 256 << 10, "the bomb is small: {} bytes", bomb.len());
    assert_eq!(png_dimensions(&bomb), Some((16384, 16384)));
    assert!(!png_preview_fits(&bomb, 0));

    let (rgba, largest) = alloc_probe::largest_during(|| decode_png_rgba(&bomb, 0));
    assert!(rgba.is_none());
    assert!(largest < 64 << 10, "decode allocated {largest} bytes");
    let (thumb, largest) = alloc_probe::largest_during(|| decode_png_thumb(&bomb));
    assert!(thumb.is_none());
    assert!(largest < 64 << 10, "thumb decode allocated {largest} bytes");
    let (built, largest) = alloc_probe::largest_during(|| {
        build_item(Captured::Image {
            images: vec![("image/png".into(), bomb.clone())],
            extras: Vec::new(),
        })
    });
    assert!(largest <= bomb.len() + (64 << 10), "item build allocated {largest} bytes");
    // The picture itself is kept (it pastes fine elsewhere); only the preview is skipped.
    let (item, payload, thumb) = built.expect("item");
    assert_eq!((item.w, item.h), (16384, 16384));
    assert!(thumb.is_none());
    assert_eq!(payload[0].1, bomb);

    // In the store: recorded, no thumbnail, nothing big decoded when the card is drawn.
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-store-bomb-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 5, 10, 64);
    assert!(st.add_image_png(&bomb));
    assert!(st.items[0].thumb.is_empty());
    assert!(st.thumb_bytes(&st.items[0]).is_none());
    let (src, largest) = alloc_probe::largest_during(|| st.preview_source(&st.items[0]));
    assert!(src.is_none());
    assert!(largest < 64 << 10, "preview lookup allocated {largest} bytes");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_decode_budget_counts_every_buffer_from_the_header() {
    // A lossless 4K screenshot gets its preview, an 8K one does not.
    let k4 = png_header(&ihdr(3840, 2160, 8, 6)).expect("4k");
    let cost = png_decode_cost(&k4, 12 << 20, THUMB_SCRATCH).expect("cost");
    assert!(cost <= DECODE_BUDGET, "{cost}");
    assert!(cost >= 3840 * 2160 * 4 + (12 << 20));
    let k8 = png_header(&ihdr(7680, 4320, 8, 2)).expect("8k");
    assert!(png_decode_cost(&k8, 1 << 20, THUMB_SCRATCH).expect("cost") > DECODE_BUDGET);
    // Non-RGBA pictures pay for their decoded rows as well as the RGBA output.
    let gray = png_header(&ihdr(4000, 4000, 8, 0)).expect("gray");
    let rgba = png_header(&ihdr(4000, 4000, 8, 6)).expect("rgba");
    assert_eq!(
        png_decode_cost(&gray, 0, 0).unwrap() - png_decode_cost(&rgba, 0, 0).unwrap()
            + (png_line_bytes(&rgba).unwrap() - png_line_bytes(&gray).unwrap()) * 2,
        4000 * 4000
    );
    // Dimensions that overflow, and malformed headers, never pass.
    let huge = png_header(&ihdr(i32::MAX as u32, i32::MAX as u32, 16, 6)).expect("huge");
    assert!(png_decode_cost(&huge, 0, 0).is_none_or(|c| c > DECODE_BUDGET));
    assert!(png_header(&ihdr(0, 10, 8, 6)).is_none());
    assert!(png_header(&ihdr(10, 10, 3, 2)).is_none());
    assert!(png_header(&ihdr(10, 10, 8, 7)).is_none());
    assert!(png_header(&ihdr(u32::MAX, 10, 8, 6)).is_none());
    // A real picture under the budget still decodes, straight into its RGBA buffer.
    let small = make_png(300, 200, 1, 2, 3);
    let (w, h, px) = decode_png_rgba(&small, 0).expect("decode");
    assert_eq!((w, h, px.len()), (300, 200, 300 * 200 * 4));
    assert_eq!(&px[..4], &[1, 2, 3, 255]);
}

#[test]
fn test_payload_is_on_disk_before_the_index_names_it() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-store-stage-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 5, 10, 64);
    // Index writes go to a queue, as on the worker thread.
    let queued: std::rc::Rc<std::cell::RefCell<Vec<IndexWrite>>> = Default::default();
    let q = queued.clone();
    st.set_index_sink(Some(Box::new(move |w| q.borrow_mut().push(w))));

    let p = prepare_item(
        Captured::Text {
            text: "first".into(),
            extras: Vec::new(),
        },
        &st.data_path(),
        true,
    )
    .expect("prepared");
    let id = p.item.id.clone();
    // Staged: complete and in place, no `.part` left, before the store even knows it.
    let item_dir = dir.join("data").join(&id);
    assert_eq!(fs::read(item_dir.join("f0")).unwrap(), b"first");
    assert!(!dir.join("data").join(format!("{id}.part")).exists());
    assert!(queued.borrow().is_empty());
    assert!(st.commit(p));
    assert_eq!(queued.borrow().len(), 1);
    assert!(String::from_utf8_lossy(&queued.borrow()[0].bytes).contains(&id));

    // The same text again replaces the item; the old folder goes only after that index.
    assert!(st.add_text("first"));
    assert_eq!(st.items.len(), 1);
    assert_ne!(st.items[0].id, id);
    assert!(item_dir.exists(), "removed before the index stopped naming it");
    let last = queued.borrow_mut().pop().expect("second index");
    assert_eq!(last.then_remove, vec![item_dir.clone()]);
    assert!(!String::from_utf8_lossy(&last.bytes).contains(&id));
    assert!(publish_index(last));
    assert!(!item_dir.exists());

    // Deleting works the same way.
    let new_dir = dir.join("data").join(&st.items[0].id);
    assert!(st.delete_index(0));
    assert!(new_dir.exists());
    let del = queued.borrow_mut().pop().expect("delete index");
    assert!(publish_index(del));
    assert!(!new_dir.exists());
    let on_disk: Value = serde_json::from_slice(&fs::read(dir.join("index.json")).unwrap()).unwrap();
    assert_eq!(on_disk["items"].as_array().map(Vec::len), Some(0));
    let _ = fs::remove_dir_all(&dir);
}
