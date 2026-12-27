// Tests moved from src/services/install/corefonts.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::{current_dir, ok, temp_root, MockRunner};

#[test]
fn mirror_retry_verifies_bytes_and_local_directory_is_reset() {
    assert_eq!(FILES.len(), 11);
    let root = temp_root("font-mirror");
    let dir = root.path("/stage");
    std::fs::create_dir(&dir).unwrap();
    let run = MockRunner::new(|tool, args| {
        if tool == Tool::Curl {
            let bytes = if args.last().unwrap().contains("netix") {
                "valid"
            } else {
                "bad"
            };
            std::fs::write(current_dir().unwrap().join("font.exe"), bytes).unwrap();
        }
        ok("")
    });
    let stage = Stage {
        dir: dir.clone(),
        runner: run.as_ref(),
        seeded: true,
    };
    download(&stage, "font.exe", &hash::sha256_hex(b"valid"), || false).unwrap();
    assert_eq!(run.lines().len(), 2);
    seed(stage.runner, Some(&stage.dir)).unwrap();
    drop(stage);
    assert!(!dir.exists());
    let inputs = run.stdin.lock().unwrap();
    assert!(inputs[0].contains("msttcorefonts/accepted-mscorefonts-eula boolean true"));
    assert!(inputs[0].contains(dir.to_str().unwrap()));
    assert_eq!(
        inputs[1],
        format!("{PACKAGE} msttcorefonts/dldir string \n")
    );
}
