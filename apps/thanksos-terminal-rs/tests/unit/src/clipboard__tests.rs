// Tests moved from src/clipboard.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_enable_primary_paste_xml_parse() {
    let tmp = std::env::temp_dir().join(format!(
        "thanksos-rust-lab-xset-{}.xml",
        std::process::id()
    ));
    fs::write(
        &tmp,
        r#"<channel name="xsettings"><property name="EnablePrimaryPaste" type="bool" value="false"/></channel>"#,
    )
    .unwrap();
    assert_eq!(read_enable_primary_paste_from_xml(&tmp), Some(false));
    let _ = fs::remove_file(&tmp);
}
