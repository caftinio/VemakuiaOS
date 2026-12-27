//! Unified kernel image assembly: systemd EFI stub + `.osrel .cmdline .uname .splash .linux
//! .initrd .ucode`, laid out exactly like systemd 259's `ukify` (checked against it byte for
//! byte), plus a valid PE checksum.

use crate::counter::Flavor;
use crate::pe::{self, NewSection};

/// Section order in every image this tool builds: the same as systemd 259's `ukify`
/// (`.linux` before `.initrd`, microcode last).
pub const SECTION_ORDER: [&str; 7] = [".osrel", ".cmdline", ".uname", ".splash", ".linux", ".initrd", ".ucode"];

pub struct UkiParts<'a> {
    pub stub: &'a [u8],
    pub linux: &'a [u8],
    pub initrd: &'a [u8],
    pub cmdline: &'a str,
    pub osrel: &'a [u8],
    pub uname: Option<&'a str>,
    pub splash: Option<&'a [u8]>,
    pub ucode: Option<&'a [u8]>,
}

const SBAT_HEADER: &str = "sbat,1,SBAT Version,sbat,1,https://github.com/rhboot/shim/blob/main/SBAT.md";
const SBAT_UKI: &str = "uki,1,UKI,uki,1,https://uapi-group.org/specifications/specs/unified_kernel_image/";

/// SBAT text of the image, merged the way `ukify` does it: one header line, then the stub's and
/// the kernel's entries, then the generic UKI entry.
pub fn merge_sbat(stub_sbat: &[u8], kernel_sbat: Option<&[u8]>) -> String {
    let mut lines: Vec<String> = vec![SBAT_HEADER.to_string()];
    for raw in std::iter::once(stub_sbat).chain(kernel_sbat) {
        let end = raw.iter().rposition(|&b| b != 0).map_or(0, |p| p + 1);
        let text = String::from_utf8_lossy(&raw[..end]);
        let mut it = text.lines();
        if it.next().is_some_and(|first| first.starts_with("sbat,")) {
            lines.extend(it.map(str::to_string));
        }
    }
    lines.push(SBAT_UKI.to_string());
    lines.push(String::new());
    lines.join("\n")
}

/// Start of a start-up image the kernel can unpack: a `newc` cpio archive (uncompressed, e.g.
/// the early microcode part) or one of the compressions initramfs-tools and the kernel support.
pub fn initrd_format(d: &[u8]) -> Option<&'static str> {
    const MAGICS: [(&[u8], &str); 9] = [
        (b"070701", "cpio"),
        (b"070702", "cpio"),
        (&[0x28, 0xb5, 0x2f, 0xfd], "zstd"),
        (&[0x1f, 0x8b], "gzip"),
        (&[0xfd, b'7', b'z', b'X', b'Z', 0], "xz"),
        (&[0x02, 0x21, 0x4c, 0x18], "lz4"),
        (&[0x89, b'L', b'Z', b'O'], "lzo"),
        (b"BZh", "bzip2"),
        (&[0x5d, 0, 0], "lzma"),
    ];
    MAGICS.iter().find(|(m, _)| d.starts_with(m)).map(|(_, n)| *n)
}

/// The embedded kernel: an x86-64 PE32+ EFI application whose NX_COMPAT claim is consistent
/// (no section both writable and executable). Returns whether it is NX-compatible.
pub fn check_kernel(linux: &[u8], machine: u16) -> Result<bool, String> {
    let k = pe::parse(linux).map_err(|e| format!("kernel: not an EFI-stub kernel image ({e})"))?;
    if !k.pe32_plus || k.machine != machine {
        return Err(format!("kernel: machine {:#06x} (PE32+ x86-64 {machine:#06x} needed)", k.machine));
    }
    if k.subsystem != pe::SUBSYSTEM_EFI_APPLICATION {
        return Err(format!("kernel: subsystem {} is not an EFI application", k.subsystem));
    }
    let nx = k.dll_characteristics & pe::DLL_NX_COMPAT != 0;
    if nx {
        if let Some(s) = k.sections.iter().find(|s| s.characteristics & pe::SCN_MEM_WRITE != 0 && s.characteristics & pe::SCN_MEM_EXECUTE != 0) {
            return Err(format!("kernel: claims NX_COMPAT but section {} is writable and executable", s.name));
        }
    }
    Ok(nx)
}

/// Build the image. The stub must be an x86-64 EFI application; the kernel an x86-64 EFI-stub
/// kernel; the start-up image a cpio archive or a compressed one. The result has passed
/// [`check_image`].
pub fn build(p: &UkiParts<'_>) -> Result<Vec<u8>, String> {
    let info = pe::parse(p.stub).map_err(|e| format!("stub: {e}"))?;
    if info.subsystem != pe::SUBSYSTEM_EFI_APPLICATION {
        return Err(format!("stub: subsystem {} is not an EFI application", info.subsystem));
    }
    if !info.pe32_plus || info.machine != pe::MACHINE_AMD64 {
        return Err(format!("stub: machine {:#06x} is not x86-64", info.machine));
    }
    let kernel_nx = check_kernel(p.linux, info.machine)?;
    if p.initrd.is_empty() {
        return Err("start-up image is empty".into());
    }
    if initrd_format(p.initrd).is_none() {
        return Err("start-up image: not a cpio archive or a known compression".into());
    }
    if p.osrel.is_empty() {
        return Err("os-release is empty".into());
    }
    let cmdline = p.cmdline.trim();
    // SBAT (needed as soon as anyone signs the image): the stub's section gets the merged text;
    // a stub without one gets a new `.sbat` section
    let mut stub = p.stub.to_vec();
    let kernel_sbat = pe::parse(p.linux).ok().and_then(|k| k.section(".sbat").map(|s| s.data(p.linux).to_vec()));
    let mut secs: Vec<NewSection<'_>> = Vec::new();
    let new_sbat;
    match info.section(".sbat") {
        Some(sb) => {
            let merged = merge_sbat(sb.data(p.stub), kernel_sbat.as_deref());
            pe::replace_section(&mut stub, ".sbat", merged.as_bytes()).map_err(|e| format!("stub: {e}"))?;
        }
        None => {
            new_sbat = merge_sbat(b"", kernel_sbat.as_deref());
            secs.push(NewSection::data(".sbat", new_sbat.as_bytes()));
        }
    }
    secs.push(NewSection::data(".osrel", p.osrel));
    if !cmdline.is_empty() {
        secs.push(NewSection::data(".cmdline", cmdline.as_bytes()));
    }
    if let Some(u) = p.uname.filter(|u| !u.is_empty()) {
        secs.push(NewSection::data(".uname", u.as_bytes()));
    }
    if let Some(s) = p.splash.filter(|s| !s.is_empty()) {
        if s.len() < 54 || &s[..2] != b"BM" {
            return Err("splash: not a BMP image".into());
        }
        secs.push(NewSection::data(".splash", s));
    }
    secs.push(NewSection { name: ".linux", data: p.linux, characteristics: pe::SCN_CODE_READ });
    secs.push(NewSection::data(".initrd", p.initrd));
    if let Some(u) = p.ucode.filter(|u| !u.is_empty()) {
        secs.push(NewSection::data(".ucode", u));
    }
    // A kernel without NX_COMPAT must not run inside an image that claims it (firmware that
    // enforces NX would refuse the image or the kernel would fault).
    let clear = if kernel_nx { 0 } else { pe::DLL_NX_COMPAT };
    let img = pe::append_sections_with(&stub, &secs, clear).map_err(|e| e.to_string())?;
    check_image(&img)?;
    Ok(img)
}

/// Last check before an image goes to the EFI partition: the PE structure ([`pe::verify`]), an
/// x86-64 EFI application with `.sbat`, `.osrel`, a valid `.linux` kernel and a `.initrd`.
pub fn check_image(img: &[u8]) -> Result<(), String> {
    let info = pe::verify(img).map_err(|e| format!("image: {e}"))?;
    if !info.pe32_plus || info.machine != pe::MACHINE_AMD64 || info.subsystem != pe::SUBSYSTEM_EFI_APPLICATION {
        return Err("image: not an x86-64 EFI application".into());
    }
    for n in [".sbat", ".osrel", ".linux", ".initrd"] {
        if info.section(n).is_none_or(|s| s.data(img).is_empty()) {
            return Err(format!("image: no {n} section"));
        }
    }
    let linux = info.section(".linux").map(|s| s.data(img)).unwrap_or_default();
    let nx = check_kernel(linux, info.machine).map_err(|e| format!("image: {e}"))?;
    if !nx && info.dll_characteristics & pe::DLL_NX_COMPAT != 0 {
        return Err("image: claims NX_COMPAT around a kernel without it".into());
    }
    if initrd_format(info.section(".initrd").map(|s| s.data(img)).unwrap_or_default()).is_none() {
        return Err("image: .initrd is not a start-up image".into());
    }
    Ok(())
}

/// `os-release` for one image: the system's file with `IMAGE_ID` / `IMAGE_VERSION` /
/// `PRETTY_NAME` set so systemd-boot orders lean images first (newest kernel first), the
/// full-driver image after them, and shows a clear title.
pub fn osrel_for(base: &str, kver: &str, flavor: Flavor) -> String {
    let mut out: String = base
        .lines()
        .filter(|l| {
            let k = l.split('=').next().unwrap_or("").trim();
            !matches!(k, "IMAGE_ID" | "IMAGE_VERSION" | "PRETTY_NAME")
        })
        .map(|l| format!("{l}\n"))
        .collect();
    let (id, title) = match flavor {
        Flavor::Lean => ("thanksos", format!("ThanksOS ({kver})")),
        Flavor::Full => ("thanksos-x-full", format!("ThanksOS ({kver}, all drivers)")),
    };
    out.push_str(&format!("PRETTY_NAME=\"{title}\"\nIMAGE_ID={id}\nIMAGE_VERSION={kver}\n"));
    out
}

/// One section of an image, for listings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionInfo {
    pub name: String,
    pub virtual_address: u32,
    pub size: u32,
    pub file_offset: u32,
}

/// Sections and checksum state of a built image.
pub fn inspect(d: &[u8]) -> Result<(Vec<SectionInfo>, String), String> {
    let info = pe::verify(d).map_err(|e| e.to_string())?;
    let secs = info
        .sections
        .iter()
        .map(|s| SectionInfo { name: s.name.clone(), virtual_address: s.virtual_address, size: s.virtual_size, file_offset: s.pointer_to_raw_data })
        .collect();
    let sum = if info.checksum == 0 { "none".to_string() } else { format!("{:#010x} (valid)", info.checksum) };
    Ok((secs, sum))
}

#[cfg(test)]
#[path = "../tests/unit/src/uki__tests.rs"]
pub(crate) mod tests;
