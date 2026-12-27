//! EDID facts that more than one program needs: a stable monitor identity (the key per-monitor
//! settings are stored under) and the HDR capability from the CTA-861 extension.
//!
//! Only parsing and read-only sysfs lookups live here. Nothing in this module ever writes to a
//! display, a connector property or a file.

use std::fs;
use std::path::{Path, PathBuf};

const HEADER: [u8; 8] = [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00];
const BLOCK: usize = 128;
/// Where the kernel lists DRM connectors.
pub const DRM_SYSFS: &str = "/sys/class/drm";

/// The 128 bytes of a block add up to 0 modulo 256 (VESA E-EDID and CTA-861 alike).
pub fn checksum_ok(block: &[u8]) -> bool {
    block.len() == BLOCK && block.iter().fold(0u8, |a, &b| a.wrapping_add(b)) == 0
}

/// Base block that starts with the EDID header, is long enough and has the right checksum. A
/// corrupt base block is no EDID: neither its identity nor anything it claims is used.
fn base(edid: &[u8]) -> Option<&[u8]> {
    let b = edid.get(..BLOCK)?;
    (b[..8] == HEADER && checksum_ok(b)).then_some(b)
}

/// Three-letter manufacturer id (`AOC`, `DEL`, …) from bytes 8–9.
pub fn pnp_id(edid: &[u8]) -> Option<String> {
    let b = base(edid)?;
    let v = u16::from_be_bytes([b[8], b[9]]);
    let letter = |shift: u16| {
        let c = ((v >> shift) & 0x1f) as u8;
        (1..=26).contains(&c).then_some((b'A' + c - 1) as char)
    };
    Some([letter(10)?, letter(5)?, letter(0)?].iter().collect())
}

/// Product code (bytes 10–11, little endian).
pub fn product_code(edid: &[u8]) -> Option<u16> {
    base(edid).map(|b| u16::from_le_bytes([b[10], b[11]]))
}

/// Numeric serial (bytes 12–15, little endian); 0 means "not given".
pub fn serial_number(edid: &[u8]) -> Option<u32> {
    base(edid).map(|b| u32::from_le_bytes([b[12], b[13], b[14], b[15]]))
}

/// Text of the display descriptor `tag` (`0xFC` name, `0xFF` serial string), trimmed.
pub fn descriptor_text(edid: &[u8], tag: u8) -> Option<String> {
    let b = base(edid)?;
    [54usize, 72, 90, 108].into_iter().find_map(|at| {
        let d = &b[at..at + 18];
        if d[..3] != [0, 0, 0] || d[3] != tag {
            return None;
        }
        let raw = &d[5..18];
        let end = raw.iter().position(|&c| c == b'\n').unwrap_or(raw.len());
        let s: String =
            raw[..end].iter().map(|&c| if c.is_ascii_graphic() || c == b' ' { c as char } else { ' ' }).collect();
        let s = s.trim().to_string();
        (!s.is_empty()).then_some(s)
    })
}

/// Monitor name from the `0xFC` descriptor.
pub fn monitor_name(edid: &[u8]) -> Option<String> {
    descriptor_text(edid, 0xFC)
}

fn fnv64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Stable identity of a monitor: `edid:<PNP>-<product hex4>-<serial hex8>`. It survives moving the
/// cable to another port. Panels without a numeric serial use an FNV-64 of the `0xFF` serial string,
/// or of the whole base block when there is none: `edid:<PNP>-<product>-h<hex16>`.
pub fn edid_key(edid: &[u8]) -> Option<String> {
    let b = base(edid)?;
    let pnp = pnp_id(edid)?;
    let product = product_code(edid)?;
    match serial_number(edid)? {
        0 => {
            let h = descriptor_text(edid, 0xFF).map_or_else(|| fnv64(b), |s| fnv64(s.as_bytes()));
            Some(format!("edid:{pnp}-{product:04x}-h{h:016x}"))
        }
        serial => Some(format!("edid:{pnp}-{product:04x}-{serial:08x}")),
    }
}

/// Two identical panels (same make, model and serial, or both without a serial and with the same
/// bytes) have the same [`edid_key`]. Such a key cannot tell them apart, so it is qualified with the
/// place it is plugged in (`edid:AOC-b483-h…@DP-1`, `@card1-DP-1` for DRM): each one keeps its own
/// settings, and a lookup never picks the wrong one of the two. Unique keys stay as they are, so
/// they still follow the monitor to another port.
pub fn qualify_duplicate_keys(keys: &mut [Option<String>], places: &[&str]) {
    let dup: Vec<bool> = keys
        .iter()
        .map(|k| k.as_ref().is_some_and(|k| keys.iter().filter(|o| o.as_deref() == Some(k.as_str())).count() > 1))
        .collect();
    for ((k, dup), place) in keys.iter_mut().zip(dup).zip(places) {
        if let Some(k) = k.as_mut().filter(|_| dup) {
            k.push('@');
            k.push_str(place);
        }
    }
}

/// HDR and colour facts of one monitor, as its EDID states them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HdrCaps {
    /// The CTA-861 HDR Static Metadata Data Block is present.
    pub static_metadata_block: bool,
    /// EOTFs: traditional gamma SDR / HDR, SMPTE ST 2084 (PQ), HLG.
    pub eotf_sdr: bool,
    pub eotf_hdr_gamma: bool,
    pub eotf_pq: bool,
    pub eotf_hlg: bool,
    /// Static Metadata Type 1 (the one HDR10 uses).
    pub metadata_type1: bool,
    /// Desired content max luminance, max frame-average and min luminance in cd/m².
    pub max_luminance: Option<f32>,
    pub max_frame_avg: Option<f32>,
    pub min_luminance: Option<f32>,
    /// Colorimetry Data Block lists BT.2020 RGB.
    pub bt2020_rgb: bool,
    /// Colorimetry Data Block lists BT.2020 YCC or cYCC.
    pub bt2020_ycc: bool,
    /// Bits per colour of the digital input (EDID 1.4 byte 20).
    pub input_bpc: Option<u8>,
    /// Highest deep colour of the HDMI VSDB / HF-VSDB (10, 12 or 16).
    pub hdmi_deep_color_bpc: Option<u8>,
}

impl HdrCaps {
    /// What HDR10 needs: the PQ curve with Type 1 static metadata.
    pub fn hdr10(&self) -> bool {
        self.eotf_pq && self.metadata_type1
    }

    /// Any HDR transfer function the display accepts.
    pub fn any_hdr(&self) -> bool {
        self.eotf_pq || self.eotf_hlg
    }

    /// Best bits per colour the link can carry, from the input field or HDMI deep colour.
    pub fn best_bpc(&self) -> Option<u8> {
        match (self.input_bpc, self.hdmi_deep_color_bpc) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    /// Short honest line: `HDR10 / PQ · HLG · 10-bit`, `None` when there is no HDR at all.
    pub fn summary(&self) -> Option<String> {
        if !self.any_hdr() {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        if self.hdr10() {
            parts.push("HDR10 / PQ".into());
        } else if self.eotf_pq {
            parts.push("PQ".into());
        }
        if self.eotf_hlg {
            parts.push("HLG".into());
        }
        if let Some(bpc) = self.best_bpc().filter(|&b| b >= 10) {
            parts.push(format!("{}-bit", bpc.min(12)));
        }
        if let Some(nits) = self.max_luminance {
            parts.push(format!("{} nits", nits.round() as u32));
        }
        Some(parts.join(" · "))
    }
}

/// `50 · 2^(cv/32)` cd/m² (CTA-861-G, max and max frame-average luminance).
pub fn luminance_from_code(cv: u8) -> f32 {
    50.0 * 2f32.powf(f32::from(cv) / 32.0)
}

/// `max · (cv/255)² / 100` cd/m² (CTA-861-G, min luminance).
pub fn min_luminance_from_code(max: f32, cv: u8) -> f32 {
    let r = f32::from(cv) / 255.0;
    max * r * r / 100.0
}

/// Data blocks of one CTA-861 extension block as `(tag, payload)`. A block with a wrong checksum,
/// or whose data block collection end (byte 2) is not one CTA-861 allows (`0`, or `4..=127`), gives
/// nothing: a corrupt extension never adds a capability.
fn cta_blocks(block: &[u8]) -> Vec<(u8, &[u8])> {
    if !checksum_ok(block) || block[0] != 0x02 || block[1] < 3 {
        return Vec::new();
    }
    match usize::from(block[2]) {
        d @ 4..BLOCK => cta_collection(&block[4..d]),
        _ => Vec::new(), // 0: neither data blocks nor timings; 1..=3 and 128..: corrupt
    }
}

/// A CTA-861 data block collection as `(tag, payload)`; a block running past its end stops the walk.
fn cta_collection(data: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < data.len() {
        let hdr = data[pos];
        let (tag, len) = (hdr >> 5, usize::from(hdr & 0x1f));
        let Some(payload) = data.get(pos + 1..pos + 1 + len) else {
            break; // a block running past the collection is not trusted
        };
        out.push((tag, payload));
        pos += 1 + len;
    }
    out
}

/// CTA-861 data blocks carried inside a DisplayID extension (tag `0x70`): some panels state HDR
/// only there, in a "CTA-861 DisplayID data block" (`0x81`). Checked like a CTA extension: the
/// 128-byte checksum and the DisplayID section bounds.
fn displayid_cta_blocks(block: &[u8]) -> Vec<(u8, &[u8])> {
    const CTA_IN_DISPLAYID: u8 = 0x81;
    if !checksum_ok(block) || block[0] != 0x70 {
        return Vec::new();
    }
    // Section: [1] version, [2] bytes of data blocks, [3] product type, [4] extension count,
    // data blocks from [5], then the section checksum.
    let len = usize::from(block[2]);
    let Some(section) = block.get(5..5 + len).filter(|_| 5 + len < BLOCK) else { return Vec::new() };
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(&[tag, _rev, n]) = section.get(pos..pos + 3) {
        let Some(payload) = section.get(pos + 3..pos + 3 + usize::from(n)) else { break };
        if tag == CTA_IN_DISPLAYID {
            out.extend(cta_collection(payload));
        }
        pos += 3 + usize::from(n);
    }
    out
}

/// HDR capability from the whole EDID (base block plus extensions). `None` when it is no EDID.
pub fn hdr_caps(edid: &[u8]) -> Option<HdrCaps> {
    let b = base(edid)?;
    let mut caps = HdrCaps::default();
    let input = b[20];
    if input & 0x80 != 0 && b[18] == 1 && b[19] >= 4 {
        caps.input_bpc = match (input >> 4) & 0x07 {
            1 => Some(6),
            2 => Some(8),
            3 => Some(10),
            4 => Some(12),
            5 => Some(14),
            6 => Some(16),
            _ => None,
        };
    }
    let mut deep_bpc: Option<u8> = None;
    let mut deep = |bpc: u8| deep_bpc = Some(deep_bpc.map_or(bpc, |b: u8| b.max(bpc)));
    let blocks = edid[BLOCK..].as_chunks::<BLOCK>().0.iter().take(usize::from(b[126]).min(7));
    for (tag, p) in blocks.flat_map(|b| if b[0] == 0x70 { displayid_cta_blocks(b) } else { cta_blocks(b) }) {
        match (tag, p) {
            // HDMI 1.4 VSDB: DC_48bit / DC_36bit / DC_30bit in byte 6.
            (3, [0x03, 0x0c, 0x00, _, _, dc, ..]) => {
                if dc & 0x40 != 0 {
                    deep(16);
                } else if dc & 0x20 != 0 {
                    deep(12);
                } else if dc & 0x10 != 0 {
                    deep(10);
                }
            }
            // HDMI Forum VSDB: DC_48/36/30bit_420 in byte 7.
            (3, [0xd8, 0x5d, 0xc4, _, _, _, dc, ..]) => {
                if dc & 0x04 != 0 {
                    deep(16);
                } else if dc & 0x02 != 0 {
                    deep(12);
                } else if dc & 0x01 != 0 {
                    deep(10);
                }
            }
            // Extended tag 5: Colorimetry Data Block.
            (7, [0x05, cm, ..]) => {
                caps.bt2020_rgb |= cm & 0x80 != 0;
                caps.bt2020_ycc |= cm & 0x60 != 0;
            }
            // Extended tag 6: HDR Static Metadata Data Block.
            (7, [0x06, eotf, sm, rest @ ..]) => {
                caps.static_metadata_block = true;
                caps.eotf_sdr = eotf & 0x01 != 0;
                caps.eotf_hdr_gamma = eotf & 0x02 != 0;
                caps.eotf_pq = eotf & 0x04 != 0;
                caps.eotf_hlg = eotf & 0x08 != 0;
                caps.metadata_type1 = sm & 0x01 != 0;
                let max = rest.first().filter(|&&c| c != 0).map(|&c| luminance_from_code(c));
                caps.max_luminance = max;
                caps.max_frame_avg = rest.get(1).filter(|&&c| c != 0).map(|&c| luminance_from_code(c));
                caps.min_luminance = match (max, rest.get(2)) {
                    (Some(m), Some(&c)) => Some(min_luminance_from_code(m, c)),
                    _ => None,
                };
            }
            // Extended tag 6 that is too short to hold the EOTF and metadata bytes.
            (7, [0x06, ..]) => caps.static_metadata_block = true,
            _ => {}
        }
    }
    caps.hdmi_deep_color_bpc = deep_bpc;
    Some(caps)
}

/// One DRM connector as sysfs shows it (`card1-HDMI-A-1`).
#[derive(Debug, Clone, PartialEq)]
pub struct DrmConnector {
    /// Directory name, e.g. `card1-HDMI-A-1`.
    pub sysfs_name: String,
    /// Connector without the card prefix, e.g. `HDMI-A-1`.
    pub connector: String,
    pub connected: bool,
    pub edid: Vec<u8>,
}

impl DrmConnector {
    pub fn name(&self) -> Option<String> {
        monitor_name(&self.edid)
    }

    pub fn key(&self) -> Option<String> {
        edid_key(&self.edid)
    }

    pub fn hdr(&self) -> Option<HdrCaps> {
        hdr_caps(&self.edid)
    }
}

/// Connected connectors with an EDID under `root` (normally [`DRM_SYSFS`]), sorted by name.
/// Read-only: only `status` and `edid` are read.
pub fn scan_connectors(root: &Path) -> Vec<DrmConnector> {
    let Ok(rd) = fs::read_dir(root) else { return Vec::new() };
    let mut out: Vec<DrmConnector> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let (card, connector) = name.split_once('-')?;
            if !card.starts_with("card") || card[4..].parse::<u32>().is_err() {
                return None;
            }
            let dir: PathBuf = e.path();
            let status = fs::read_to_string(dir.join("status")).unwrap_or_default();
            let edid = read_small(&dir.join("edid"));
            Some(DrmConnector {
                connector: connector.to_string(),
                connected: status.trim() == "connected",
                edid,
                sysfs_name: name,
            })
        })
        .filter(|c| c.connected && base(&c.edid).is_some())
        .collect();
    out.sort_by(|a, b| a.sysfs_name.cmp(&b.sysfs_name));
    out
}

/// At most 32 KiB (EDIDs are at most a few blocks; sysfs never hands more).
fn read_small(path: &Path) -> Vec<u8> {
    use std::io::Read;
    let mut buf = Vec::new();
    if let Ok(f) = fs::File::open(path) {
        let _ = f.take(32 * 1024).read_to_end(&mut buf);
    }
    buf
}

#[cfg(test)]
#[path = "../tests/unit/src/edid__tests.rs"]
pub(crate) mod tests;
