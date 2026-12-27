// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn no_landlock_means_no_job() {
    assert!(matches!(sandbox_verdict(Ok(sandbox::Status::Unavailable)), Err(Error::Refused(_))));
    assert!(matches!(sandbox_verdict(Err(io::Error::other("x"))), Err(Error::Refused(_))));
    assert_eq!(sandbox_verdict(Ok(sandbox::Status::Enforced(6))).unwrap()["landlock"], 6);
}
