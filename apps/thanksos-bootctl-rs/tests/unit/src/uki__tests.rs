// Tests moved from src/uki.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::pe::tests::fake_stub;

/// An x86-64 EFI-stub-like kernel: the fake stub's headers and sections, padded to `len`
/// with a pattern (the overlay is never parsed).
pub fn fake_kernel(len: usize) -> Vec<u8> {
    let mut k = fake_stub(false);
    let base = k.len();
    k.extend((base..len.max(base)).map(|i| (i * 7 % 256) as u8));
    k
}

pub fn fake_initrd(len: usize, fill: u8) -> Vec<u8> {
    let mut v = b"070701".to_vec();
    v.resize(len.max(6), fill);
    v
}

#[test]
fn builds_a_valid_uki_with_linux_last() {
    let stub = fake_stub(false);
    let linux = fake_kernel(70_000);
    let initrd = fake_initrd(33_333, 0x5a);
    let splash = thanksos_bootlogo::render_bmp(&thanksos_bootlogo::Logo::for_screen(1920, 1080));
    let osrel = osrel_for("NAME=\"ThanksOS\"\nPRETTY_NAME=\"old\"\nID=debian\n", "7.3.8-thanksos2", Flavor::Lean);
    let img = build(&UkiParts {
        stub: &stub,
        linux: &linux,
        initrd: &initrd,
        cmdline: "root=UUID=x ro quiet thanksos.boot=lean\n",
        osrel: osrel.as_bytes(),
        uname: Some("7.3.8-thanksos2"),
        splash: Some(&splash),
        ucode: None,
    })
    .unwrap();
    let info = pe::verify(&img).unwrap();
    let names: Vec<&str> = info.sections.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, [".text", ".data", ".reloc", ".sbat", ".osrel", ".cmdline", ".uname", ".splash", ".linux", ".initrd"]);
    assert_eq!(info.section(".linux").unwrap().characteristics, pe::SCN_CODE_READ);
    assert_eq!(info.section(".initrd").unwrap().characteristics, pe::SCN_DATA_READ);
    let sec = |n: &str| info.section(n).unwrap().data(&img).to_vec();
    assert_eq!(sec(".cmdline"), b"root=UUID=x ro quiet thanksos.boot=lean");
    assert_eq!(sec(".uname"), b"7.3.8-thanksos2");
    assert_eq!(sec(".splash"), splash);
    assert_eq!(sec(".initrd"), initrd);
    assert_eq!(sec(".linux"), linux);
    let os = String::from_utf8(sec(".osrel")).unwrap();
    assert!(os.contains("IMAGE_ID=thanksos\nIMAGE_VERSION=7.3.8-thanksos2\n"));
    assert!(os.contains("PRETTY_NAME=\"ThanksOS (7.3.8-thanksos2)\""));
    assert!(!os.contains("old"));
    let (list, sum) = inspect(&img).unwrap();
    assert_eq!(list.last().unwrap().name, ".initrd");
    assert!(sum.ends_with("(valid)"));
}

#[test]
fn sbat_merge_matches_ukify() {
    let stub = b"sbat,1,SBAT Version,sbat,1,https://github.com/rhboot/shim/blob/main/SBAT.md\nsystemd-stub,1,The systemd Developers,systemd,259,https://systemd.io/\n\0\0\0";
    let kernel = b"sbat,1,SBAT Version,sbat,1,https://github.com/rhboot/shim/blob/main/SBAT.md\nlinux,1,Red Hat,linux,6.0,mail:secalert@redhat.com\n";
    assert_eq!(
        merge_sbat(stub, Some(kernel)),
        format!("{SBAT_HEADER}\nsystemd-stub,1,The systemd Developers,systemd,259,https://systemd.io/\nlinux,1,Red Hat,linux,6.0,mail:secalert@redhat.com\n{SBAT_UKI}\n")
    );
    assert_eq!(merge_sbat(b"garbage", Some(b"\0\0")), format!("{SBAT_HEADER}\n{SBAT_UKI}\n"));
}

#[test]
fn nx_compat_follows_the_kernel() {
    let mut stub = fake_stub(false);
    let opt = 0x84 + 20;
    stub[opt + 70..opt + 72].copy_from_slice(&0x0160u16.to_le_bytes());
    let mut kernel_nx = fake_stub(false);
    kernel_nx[opt + 70..opt + 72].copy_from_slice(&0x0100u16.to_le_bytes());
    let kernel_no_nx = fake_stub(false);
    let parts = |k: &'static [u8]| UkiParts { stub: Box::leak(stub.clone().into_boxed_slice()), linux: k, initrd: b"070701", cmdline: "", osrel: b"ID=x\n", uname: None, splash: None, ucode: None };
    let with = build(&parts(Box::leak(kernel_nx.into_boxed_slice()))).unwrap();
    assert_eq!(pe::verify(&with).unwrap().dll_characteristics, 0x0160);
    let without = build(&parts(Box::leak(kernel_no_nx.into_boxed_slice()))).unwrap();
    assert_eq!(pe::verify(&without).unwrap().dll_characteristics, 0x0060, "NX_COMPAT cleared, checksum still valid");
}

#[test]
fn refuses_wrong_inputs() {
    let stub = fake_stub(false);
    let linux = fake_kernel(100);
    let base = UkiParts { stub: &stub, linux: &linux, initrd: b"\x28\xb5\x2f\xfd-zstd", cmdline: "", osrel: b"ID=x\n", uname: None, splash: None, ucode: None };
    assert!(build(&base).is_ok());
    assert!(build(&UkiParts { linux: b"ELF.....", ..base }).is_err());
    assert!(build(&UkiParts { initrd: b"", ..base }).is_err());
    // a start-up image the kernel cannot unpack
    assert!(build(&UkiParts { initrd: b"not a cpio", ..base }).unwrap_err().contains("start-up image"));
    // MZ alone is not a kernel; a wrong-architecture kernel is refused
    let mut mz = vec![0u8; 0x400];
    mz[..2].copy_from_slice(b"MZ");
    assert!(build(&UkiParts { linux: &mz, ..base }).unwrap_err().starts_with("kernel: not an EFI-stub kernel"));
    let mut arm = linux.clone();
    arm[0x84..0x86].copy_from_slice(&0xaa64u16.to_le_bytes());
    assert!(build(&UkiParts { linux: &arm, ..base }).unwrap_err().contains("machine 0xaa64"));
    let mut arm_stub = stub.clone();
    arm_stub[0x84..0x86].copy_from_slice(&0xaa64u16.to_le_bytes());
    assert!(build(&UkiParts { stub: &arm_stub, ..base }).unwrap_err().starts_with("stub: machine"));
    // a kernel that claims NX_COMPAT with a writable + executable section is inconsistent
    let mut wx = linux.clone();
    let opt = 0x84 + 20;
    wx[opt + 70..opt + 72].copy_from_slice(&0x0100u16.to_le_bytes());
    let text_flags = 0x84 + 20 + 240 + 36;
    wx[text_flags..text_flags + 4].copy_from_slice(&0xe000_0020u32.to_le_bytes());
    assert!(build(&UkiParts { linux: &wx, ..base }).unwrap_err().contains("writable and executable"));
    assert!(build(&UkiParts { splash: Some(b"PNG"), ..base }).is_err());
    let mut not_efi = stub.clone();
    let opt = 0x84 + 20;
    not_efi[opt + 68] = 3; // console subsystem
    assert!(build(&UkiParts { stub: &not_efi, ..base }).is_err());
}

#[test]
fn stub_without_sbat_gets_one() {
    let stub = fake_stub(false);
    assert!(pe::parse(&stub).unwrap().section(".sbat").is_none());
    let linux = fake_kernel(5000);
    let img = build(&UkiParts { stub: &stub, linux: &linux, initrd: b"070701", cmdline: "", osrel: b"ID=x\n", uname: None, splash: None, ucode: None }).unwrap();
    let info = pe::verify(&img).unwrap();
    let sbat = String::from_utf8(info.section(".sbat").unwrap().data(&img).to_vec()).unwrap();
    assert_eq!(sbat, format!("{SBAT_HEADER}\n{SBAT_UKI}\n"));
}

#[test]
fn check_image_is_the_publish_gate() {
    let stub = fake_stub(false);
    let linux = fake_kernel(5000);
    let img = build(&UkiParts { stub: &stub, linux: &linux, initrd: b"070701", cmdline: "q", osrel: b"ID=x\n", uname: None, splash: None, ucode: None }).unwrap();
    check_image(&img).unwrap();
    // any structural damage is caught before the file is written
    let i = pe::parse(&img).unwrap();
    let mut bad = img.clone();
    bad[i.checksum_off] ^= 1;
    assert!(check_image(&bad).unwrap_err().contains("checksum"));
    let mut bad = img.clone();
    bad[i.opt_off + 56..i.opt_off + 60].copy_from_slice(&0u32.to_le_bytes()); // SizeOfImage wrapped to 0
    assert!(check_image(&bad).is_err());
    // the stub alone is not a bootable image
    assert!(check_image(&stub).unwrap_err().contains("no .sbat"));
}
