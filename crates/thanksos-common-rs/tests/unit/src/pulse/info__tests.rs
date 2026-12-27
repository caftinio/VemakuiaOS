// Tests moved from src/pulse/info.rs (module `tests`). Compiled only in test builds.
use super::super::wire::TagReader;
use super::*;

#[test]
fn list_and_proplist_sizes_are_capped() {
    let mut w = TagWriter::new();
    for i in 0..=MAX_LIST_ENTRIES as u32 {
        w.u32(i);
    }
    let mut r = TagReader::new(w.payload());
    assert!(parse_list(&mut r, |r| r.u32()).is_err(), "one past the cap");
    let mut w = TagWriter::new();
    for i in 0..MAX_LIST_ENTRIES as u32 {
        w.u32(i);
    }
    let mut r = TagReader::new(w.payload());
    assert_eq!(parse_list(&mut r, |r| r.u32()).unwrap().len(), MAX_LIST_ENTRIES);

    let pairs: Vec<(String, String)> =
        (0..=super::super::wire::MAX_PROPLIST_ENTRIES).map(|i| (format!("k{i}"), "v".into())).collect();
    let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut w = TagWriter::new();
    w.proplist(&Proplist::from_pairs(&refs));
    assert!(TagReader::new(w.payload()).proplist().is_err());
    let mut w = TagWriter::new();
    w.proplist(&Proplist::from_pairs(&refs[1..]));
    assert_eq!(TagReader::new(w.payload()).proplist().unwrap().0.len(), refs.len() - 1);
}
