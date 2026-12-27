// Tests moved from src/media.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_percent_decode_and_fallback_name() {
    assert_eq!(percent_decode("/tmp/my%20cover.png"), "/tmp/my cover.png");
    assert_eq!(
        fallback_player_name("org.mpris.MediaPlayer2.mpv.instance123"),
        "Mpv"
    );
}
