// Tests moved from src/netdisc.rs (module `tests`). Compiled only in test builds.
use super::*;

fn h(name: &str, host: &str, addr: Option<&str>) -> SmbHost {
    SmbHost { name: name.into(), host: host.into(), address: addr.map(str::to_string) }
}

#[test]
fn gate_blocks_live_network_in_unit_tests() {
    assert!(live_blocked());
    assert!(gio_network_hosts(Duration::from_millis(10)).is_empty());
    assert!(avahi_browse_smb(Duration::from_millis(10)).is_none());
    assert!(list_host_shares_live("server-a.local", None).is_err());
}

#[test]
fn parses_gio_network_listing() {
    let out = "dnssd-server-server-a._smb._tcp\t0\t(shortcut)\tstandard::display-name=server-a standard::target-uri=smb://server-a.local:445/\n\
               smb-root\t0\t(shortcut)\tstandard::display-name=Workgroup Network standard::target-uri=smb:///\n\
               dnssd-server-box._sftp-ssh._tcp\t0\t(shortcut)\tstandard::display-name=box standard::target-uri=sftp://box.local/\n\
               dnssd-server-My NAS._smb._tcp\t0\t(shortcut)\tstandard::display-name=My NAS standard::target-uri=smb://user@[fe80::1]:445/\n\
               garbage line\n";
    let hosts = parse_gio_network(out);
    assert_eq!(hosts, vec![h("server-a", "server-a.local", None), h("My NAS", "fe80::1", None)]);
    assert_eq!(hosts[1].uri(), "smb://[fe80::1]/");
}

#[test]
fn parses_gio_share_listing_and_hides_admin_shares() {
    let out = "Media Files\t0\t(mountable)\tstandard::display-name=Media Files standard::target-uri=smb://server-a.local/Media%20Files\n\
               Backup\t0\t(mountable)\tstandard::display-name=Backup standard::target-uri=smb://server-a.local/Backup\n\
               IPC$\t0\t(mountable)\tstandard::display-name=IPC$ standard::target-uri=smb://server-a.local/IPC%24\n\
               backup\t0\t(mountable)\tstandard::display-name=backup standard::target-uri=smb://server-a.local/backup\n";
    let shares = parse_gio_shares("server-a.local", out);
    assert_eq!(
        shares,
        vec![
            SmbShare { name: "Media Files".into(), uri: "smb://server-a.local/Media%20Files/".into() },
            SmbShare { name: "Backup".into(), uri: "smb://server-a.local/Backup/".into() },
        ]
    );
}

#[test]
fn parses_smbclient_grepable_listing() {
    let out = "Disk|Media Files|\nDisk|Docs|team docs\nIPC|IPC$|IPC Service (server-a)\nDisk|print$|Printer Drivers\nSMB1 disabled -- no workgroup available\n";
    let names: Vec<String> = parse_smbclient_shares("10.0.0.5", out).into_iter().map(|s| s.name).collect();
    assert_eq!(names, vec!["Media Files", "Docs"]);
    assert_eq!(parse_smbclient_shares("10.0.0.5", out)[1].uri, "smb://10.0.0.5/Docs/");
}

#[test]
fn dedups_hosts_by_name_local_suffix_and_address() {
    let list = vec![
        h("server-a", "server-a.local", Some("10.0.0.5")),
        h("server-a", "SERVER-A.local.", None),
        h("other", "server-a", None),
        h("byip", "10.0.0.5", Some("10.0.0.5")),
        h("server-b", "server-b.local", None),
    ];
    let out = dedup_hosts(list);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].host, "server-a.local");
    assert_eq!(out[1].host, "server-b.local");
}

#[test]
fn builds_and_parses_host_uris() {
    assert_eq!(host_uri("server-a.local"), "smb://server-a.local/");
    assert_eq!(host_uri("fe80::1"), "smb://[fe80::1]/");
    assert_eq!(share_uri("server-a", "My Share"), "smb://server-a/My%20Share/");
    assert_eq!(host_only_target("smb://server-a.local/"), Some("server-a.local".into()));
    assert_eq!(host_only_target("SMB://user@server-a:445"), Some("server-a".into()));
    assert_eq!(host_only_target("\\\\server-a"), Some("server-a".into()));
    assert_eq!(host_only_target("\\\\server-a\\"), Some("server-a".into()));
    assert_eq!(host_only_target("//10.0.0.5/"), Some("10.0.0.5".into()));
    assert_eq!(host_only_target("smb://[fe80::1]:445/"), Some("fe80::1".into()));
    assert_eq!(host_only_target("smb://server-a/share"), None);
    assert_eq!(host_only_target("\\\\server-a\\share"), None);
    assert_eq!(host_only_target("/home"), None);
    assert_eq!(host_key("Server-A.local."), "server-a");
    assert_eq!(friendly_host("server-a.local"), "server-a");
    assert_eq!(friendly_host("10.0.0.5"), "10.0.0.5");
}

#[test]
fn dbus_call_roundtrips_through_parser() {
    let raw = build_call(
        7,
        "/",
        Some(AVAHI_SERVER),
        "ServiceBrowserNew",
        AVAHI_DEST,
        &[Arg::I(-1), Arg::I(-1), Arg::S(SMB_TYPE), Arg::S("local"), Arg::U(0)],
    );
    assert_eq!(raw.len() % 4, 0);
    assert_eq!(msg_len(&raw), Some(raw.len()));
    let m = parse_msg(&raw).expect("parse");
    assert_eq!(m.kind, 1);
    assert_eq!(m.path, "/");
    assert_eq!(m.iface, AVAHI_SERVER);
    assert_eq!(m.member, "ServiceBrowserNew");
    assert_eq!(m.signature, "iissu");
    let mut r = m.rd();
    assert_eq!(r.i32(), Some(-1));
    assert_eq!(r.i32(), Some(-1));
    assert_eq!(r.str().as_deref(), Some(SMB_TYPE));
    assert_eq!(r.str().as_deref(), Some("local"));
    assert_eq!(r.u32(), Some(0));
}

/// Hand-built `ItemNew` signal and `ResolveService` reply as Avahi sends them.
fn fake_msg(kind: u8, path: &str, member: &str, sig: &str, reply: Option<u32>, body: Wr) -> Vec<u8> {
    let mut m = Wr::default();
    m.u8(b'l');
    m.u8(kind);
    m.u8(0);
    m.u8(1);
    m.u32(body.b.len() as u32);
    m.u32(99);
    m.u32(0);
    let fs = m.b.len();
    m.pad(8);
    m.u8(1);
    m.sig("o");
    m.str(path);
    m.pad(8);
    m.u8(2);
    m.sig("s");
    m.str(AVAHI_BROWSER);
    m.pad(8);
    m.u8(3);
    m.sig("s");
    m.str(member);
    if let Some(rs) = reply {
        m.pad(8);
        m.u8(5);
        m.sig("u");
        m.u32(rs);
    }
    m.pad(8);
    m.u8(8);
    m.sig("g");
    m.sig(sig);
    let flen = (m.b.len() - fs) as u32;
    m.b[12..16].copy_from_slice(&flen.to_le_bytes());
    m.pad(8);
    m.b.extend_from_slice(&body.b);
    m.b
}

#[test]
fn parses_avahi_item_new_and_resolve_reply() {
    let mut b = Wr::default();
    b.i32(2);
    b.i32(0);
    b.str("server-a");
    b.str(SMB_TYPE);
    b.str("local");
    b.u32(4);
    let raw = fake_msg(4, "/Client1/ServiceBrowser1", "ItemNew", "iissssu", None, b);
    let m = parse_msg(&raw).unwrap();
    assert_eq!(m.member, "ItemNew");
    assert_eq!(parse_item_new(&m), Some((2, 0, "server-a".into(), SMB_TYPE.into(), "local".into())));

    let mut b = Wr::default();
    b.i32(2);
    b.i32(0);
    b.str("server-a");
    b.str(SMB_TYPE);
    b.str("local");
    b.str("server-a.local");
    b.i32(0);
    b.str("10.0.0.5");
    b.pad(2);
    b.b.extend_from_slice(&445u16.to_le_bytes());
    let raw = fake_msg(2, "/", "ResolveService", "iissssisqaayu", Some(5), b);
    let m = parse_msg(&raw).unwrap();
    assert_eq!(m.reply_serial, Some(5));
    assert_eq!(parse_resolve_reply(&m), Some(("server-a.local".into(), "10.0.0.5".into())));
}

#[test]
fn unresolved_services_keep_only_host_like_names() {
    let mut resolved = HashMap::new();
    resolved.insert("Office Files".to_string(), ("filebox.local.".to_string(), "10.0.0.9".to_string()));
    let names = vec!["Office Files".to_string(), "server-c".to_string(), "Weird Name".to_string()];
    let out = hosts_from_services(&names, &resolved);
    assert_eq!(
        out,
        vec![
            h("Office Files", "filebox.local", Some("10.0.0.9")),
            h("server-c", "server-c.local", None),
        ]
    );
}

#[test]
fn parses_mock_file() {
    let m = parse_mock(r#"{"hosts":[{"host":"server-a.local"},{"name":"B","host":"10.0.0.6"},{"host":""}],"shares":{"server-a.local":["Docs"]}}"#).unwrap();
    assert_eq!(m.hosts, vec![h("server-a", "server-a.local", None), h("B", "10.0.0.6", None)]);
    assert_eq!(m.shares.get("server-a"), Some(&vec!["Docs".to_string()]));
}

#[test]
fn appends_discovered_hosts_without_duplicates() {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let hosts = vec![
        h("server-a", "server-a.local", Some("10.0.0.5")),
        h("server-b", "server-b.local", None),
    ];
    crate::fs_ops::append_discovered_hosts(&mut out, &mut seen, &hosts);
    // A second scan (other source, other spelling, by address) adds nothing new.
    let again = vec![h("SERVER-A", "server-a", None), h("x", "10.0.0.5", Some("10.0.0.5")), h("server-b", "Server-B.local.", None)];
    crate::fs_ops::append_discovered_hosts(&mut out, &mut seen, &again);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].name, "server-a");
    assert_eq!(out[0].path, std::path::PathBuf::from("smb://server-a.local/"));
    assert_eq!(out[0].kind_label, "Network computer (SMB)");
    assert!(out.iter().all(|e| e.is_dir));
}

#[test]
fn share_entries_reuse_existing_mounts() {
    let shares = vec![
        SmbShare { name: "Docs".into(), uri: share_uri("server-a.local", "Docs") },
        SmbShare { name: "Media Files".into(), uri: share_uri("server-a.local", "Media Files") },
    ];
    let items = crate::fs_ops::host_share_entries(&shares, |s| (s == "Docs").then(|| "/tmp/mounted-docs".into()));
    assert_eq!(items[0].path, std::path::PathBuf::from("/tmp/mounted-docs"));
    assert_eq!(items[0].kind_label, "Shared folder (connected)");
    assert_eq!(items[1].path, std::path::PathBuf::from("smb://server-a.local/Media%20Files/"));
    assert_eq!(items[1].kind_label, "Shared folder");
    // The unmounted share address parses back for the mount + credentials flow.
    let t = crate::netmap::parse_target(&items[1].path.to_string_lossy()).unwrap();
    assert_eq!(t, crate::netmap::MapTarget::Smb { server: "server-a.local".into(), share: "Media Files".into(), rest: vec![] });
}

#[test]
fn finds_kernel_cifs_mount_of_a_share() {
    let mounts = "//server-a/Docs /mnt/docs cifs rw 0 0\n//server-a.local/My\\040Share /mnt/my\\040share cifs rw 0 0\n/dev/sda1 / ext4 rw 0 0\n";
    assert_eq!(crate::fs_ops::cifs_mount_for(mounts, "server-a.local", "docs"), Some("/mnt/docs".into()));
    assert_eq!(crate::fs_ops::cifs_mount_for(mounts, "SERVER-A", "My Share"), Some("/mnt/my share".into()));
    assert_eq!(crate::fs_ops::cifs_mount_for(mounts, "server-b", "Docs"), None);
}

#[test]
fn mock_list_drives_the_cache_without_network() {
    let mut shares = HashMap::new();
    shares.insert(host_key("server-a.local"), vec!["Docs".to_string(), "Media".to_string()]);
    set_mock(Some((vec![h("server-a", "server-a.local", None), h("server-a", "SERVER-A", None)], shares)));
    request_hosts();
    let (hosts, scanning) = cached_hosts();
    assert!(!scanning);
    assert_eq!(hosts, vec![h("server-a", "server-a.local", None)]);
    request_shares("server-a.local");
    let v = cached_shares("server-a");
    assert!(!v.scanning && v.error.is_none());
    assert_eq!(v.shares.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["Docs", "Media"]);
    assert_eq!(v.shares[0].uri, "smb://server-a.local/Docs/");
    request_shares("server-z");
    assert!(cached_shares("server-z").error.is_some());
    invalidate();
    set_mock(None);
    // Without a mock, unit tests never start a live scan.
    request_hosts();
    assert_eq!(cached_hosts(), (Vec::new(), false));
    request_shares("server-a");
    assert!(cached_shares("server-a").error.unwrap().contains("disabled"));
}

#[test]
fn network_host_location_texts() {
    use crate::render::Location;
    let loc = Location::NetworkHost("server-a.local".into());
    assert_eq!(loc.title(), "server-a");
    assert_eq!(loc.address_text(), "\\\\server-a.local");
    assert_eq!(loc.kind_str(), "nethost");
    assert_eq!(host_only_target(&loc.address_text()), Some("server-a.local".into()));
    let crumbs = crate::render::build_breadcrumbs(&loc, &[], &[]);
    assert_eq!(crumbs.len(), 2);
    assert_eq!(crumbs[0].1, Location::Network);
    assert_eq!(crumbs[1].0, "server-a");
}

#[test]
fn not_mounted_error_detection_and_formatting() {
    assert!(is_not_mounted_error(
        "gio: smb://server-a.local/: The specified location is not mounted"
    ));
    assert!(!is_not_mounted_error("gio: smb://server-a.local/: Connection refused"));

    // When gio list failed with "not mounted" and gio mount gave the real reason, surface mount_err.
    let msg = format_share_list_error(
        "server-a.local",
        "gio: smb://server-a.local/: The specified location is not mounted",
        "gio: smb://server-a.local/: Failed to retrieve share list from server: Connection refused",
        "",
    );
    assert!(msg.contains("Connection refused"), "got: {msg}");
    assert!(!msg.contains("not mounted"), "got: {msg}");

    // When only "not mounted" was returned, show a friendly offline/sign-in hint instead of raw GVFS wording.
    let fallback = format_share_list_error(
        "server-a.local",
        "gio: smb://server-a.local/: The specified location is not mounted",
        "",
        "",
    );
    assert!(fallback.contains("server-a"), "got: {fallback}");
    assert!(!fallback.contains("The specified location is not mounted"), "got: {fallback}");
}

#[test]
fn validates_smb_hostnames_and_rejects_option_injection() {
    for good in ["server-a.local", "10.0.0.5", "fe80::1", "MY_NAS", "files.lan."] {
        assert!(is_valid_smb_host(good), "expected valid host: {good}");
    }
    for bad in [
        "",
        "   ",
        "-o",
        "--option=1",
        "-L",
        "host/share",
        "host;id",
        "host$(whoami)",
        "host name",
        "...",
        ":::",
    ] {
        assert!(!is_valid_smb_host(bad), "expected invalid host: {bad}");
    }
    assert_eq!(host_only_target("smb://-evil/"), None);
    assert_eq!(host_only_target("smb://--option=foo/"), None);
}
