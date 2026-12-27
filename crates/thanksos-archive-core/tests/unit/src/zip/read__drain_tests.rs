// Tests moved from src/zip/read.rs (module `drain_tests`). Compiled only in test builds.
use super::*;

#[test]
fn codec_members_are_drained_to_their_end() {
    let p = std::env::temp_dir().join(format!("thanksos-zip-drain-{}", std::process::id()));
    std::fs::write(&p, vec![7u8; 10_000]).unwrap();
    let f = File::open(&p).unwrap();
    let shared = Shared(Arc::new(Mutex::new(Source::Plain(PosReader { file: &f, pos: 0, left: 10_000 }))));
    // A decoder that stops early (as one does at its end marker).
    let mut d = Decoder::Other(Box::new(shared.clone().take(10)), shared.clone());
    let mut first = Vec::new();
    d.read_to_end(&mut first).unwrap();
    assert_eq!(first.len(), 10);
    d.drain().unwrap();
    let Source::Plain(r) = &*shared.0.lock().unwrap() else { unreachable!() };
    assert_eq!(r.left, 0, "the rest of the member was read, so its tag gets checked");
    let _ = std::fs::remove_file(&p);
}
