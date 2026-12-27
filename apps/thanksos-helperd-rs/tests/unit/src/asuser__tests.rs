// Tests moved from src/asuser.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::hash::sha256_hex;
use crate::testing::temp_root;

fn me() -> u32 {
    // SAFETY: `geteuid` has no preconditions.
    unsafe { libc::geteuid() }
}

#[test]
fn links_anywhere_on_the_way_are_refused() {
    let r = temp_root("asuser");
    r.write("/home/u/a.deb", "x");
    assert!(open(&r.path("/"), "/home/u/a.deb", me()).is_ok());
    r.link("/home/u/b.deb", "a.deb");
    r.link("/home/v", "u");
    r.link("/home/u/abs.deb", r.path("/home/u/a.deb").to_str().unwrap());
    for no in ["/home/u/b.deb", "/home/v/a.deb", "/home/u/abs.deb"] {
        assert!(open(&r.path("/"), no, me()).unwrap_err().contains("link"), "{no}");
    }
    assert!(open(&r.path("/home"), "/../home/u/a.deb", me()).is_err());
    assert!(open(&r.path("/"), "/home/u/none.deb", me()).is_err());
}

#[test]
fn another_user_is_never_played_without_the_right_to() {
    let r = temp_root("asuser-other");
    r.write("/a.deb", "x");
    if me() != 0 {
        assert!(open(&r.path("/"), "/a.deb", me() + 1).unwrap_err().contains("as the caller"));
        assert!(open(&r.path("/"), "/a.deb", 0).is_err());
    }
    // The rights of an account are found by its number; an unknown one is refused.
    assert!(identity(me()).is_ok_and(|i| i.uid == me() && i.groups.contains(&i.gid)));
    assert!(identity(u32::MAX - 7).is_err());
}

#[test]
fn only_the_shown_content_is_staged() {
    let r = temp_root("stage");
    r.write("/home/u/a.deb", "content");
    let (dir, sha) = (r.path("/staging"), sha256_hex(b"content"));
    let go = |path: &str, sha: &str, max| stage(&r.path("/"), path, me(), sha, &dir, max);
    let f = go("/home/u/a.deb", &sha, 100).unwrap();
    assert_eq!(fs::read(&f).unwrap(), b"content");
    assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
    fs::remove_file(f).unwrap();
    assert!(go("/home/u/a.deb", &sha256_hex(b"other"), 100).unwrap_err().contains("checksum"));
    assert!(go("/home/u/a.deb", &sha, 3).is_err());
    assert!(go("/home/u", &sha, 100).is_err());
    let fifo = CString::new(r.path("/home/u/pipe.deb").to_str().unwrap()).unwrap();
    // SAFETY: a valid C string for the call.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    assert!(go("/home/u/pipe.deb", &sha, 100).unwrap_err().contains("regular"));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "no half copy stays");
    // A planted staging folder is not used.
    r.link("/linked", r.path("/home").to_str().unwrap());
    assert!(stage(&r.path("/"), "/home/u/a.deb", me(), &sha, &r.path("/linked"), 100).is_err());
}
