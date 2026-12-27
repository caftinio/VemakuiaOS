// Tests moved from src/cups.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_parse_options_quoted() {
    let m = parse_options(
        "printer-info='Office Laser' printer-location='Room 2' printer-state=4 device-uri=ipp://192.0.2.5/ipp/print",
    );
    assert_eq!(m.get("printer-info").map(String::as_str), Some("Office Laser"));
    assert_eq!(m.get("printer-location").map(String::as_str), Some("Room 2"));
    assert_eq!(m.get("printer-state").map(String::as_str), Some("4"));
    assert_eq!(
        m.get("device-uri").map(String::as_str),
        Some("ipp://192.0.2.5/ipp/print")
    );
}

#[test]
fn test_parse_jobs_and_lpq() {
    let jobs = parse_jobs(
        "Office_Laser-12 jdoe 1024 Tue Nov 19 10:00:00 2026\n\
         \tAlerts: none\n\
         Office_Laser-13 jdoe 2048 Tue Nov 19 10:01:00 2026\n\
         \tAlerts: job-hold-until-specified\n",
    );
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0].id, "Office_Laser-12");
    assert!(!jobs[0].held);
    assert!(jobs[1].held);

    let lpq = parse_lpq(
        "Rank    Owner   Job     File(s)                         Total Size\n\
         active  jdoe    12      letter.txt                      1024 bytes\n\
         1st     jdoe    13      report.pdf                      2048 bytes\n",
    );
    assert_eq!(lpq.get(&12), Some(&("active".into(), "letter.txt".into())));
    assert_eq!(lpq.get(&13), Some(&("1st".into(), "report.pdf".into())));
}

#[test]
fn test_queue_name_sanitizes() {
    assert_eq!(queue_name("Print Co LaserJet 100"), "Print_Co_LaserJet_100");
    assert_eq!(queue_name("  !!!  "), "Printer");
}

#[test]
fn test_queue_name_never_reads_as_an_option() {
    assert_eq!(queue_name("-x evil"), "x_evil");
    assert_eq!(queue_name("--all"), "all");
    assert_eq!(queue_name("_-_-"), "Printer");
    assert_eq!(queue_name("Принтер"), "Printer");
    assert_eq!(queue_name("a/../../etc"), "a_etc");
    let long = queue_name(&"A".repeat(10_000));
    assert_eq!(long.len(), 127);
    for n in ["-x", "\u{0}-y", "\t-z"] {
        assert!(!queue_name(n).starts_with('-'), "{n}");
    }
}

#[test]
fn test_cups_bin_rejects_system_dirs() {
    assert!(is_system_bin_dir(Path::new("/usr/bin")));
    assert!(is_system_bin_dir(Path::new("/bin")));
    assert!(is_system_bin_dir(Path::new("/usr/local/bin")));
    assert!(is_system_bin_dir(Path::new("/sbin")));
    assert!(!is_system_bin_dir(Path::new("/tmp")));
}
