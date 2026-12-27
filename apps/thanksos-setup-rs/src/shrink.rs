//! Pure-Rust partition shrink planner for dual-boot installation (`ShrinkAndInstallAlong`).
//!
//! Computes MiB-aligned shrink bounds (`min_existing_bytes`, `min_thanksos_bytes`), validates safety
//! invariants, and builds exact `ntfsresize` / `e2fsck -f` + `resize2fs` / `sfdisk` command plans
//! without ever touching real disks in unit tests.

use crate::plan::{GIB, MIN_ROOT_PART_BYTES};
use crate::probe::{disk_of_partition, partition_number, DiskInfo, PartInfo, LINUX_PARTTYPE};
use serde::{Deserialize, Serialize};

/// Binary mebibyte (`1024 * 1024`).
pub const MIB: u64 = 1024 * 1024;
/// Minimum source partition size eligible for dual-boot shrinking (40 GiB).
pub const MIN_SHRINK_SOURCE_BYTES: u64 = 40 * GIB;
/// Minimum floor size preserved for the existing OS partition after shrinking (16 GiB).
pub const MIN_EXISTING_FLOOR_BYTES: u64 = 16 * GIB;
/// Minimum space required for the new ThanksOS partition (20 GiB).
pub const MIN_THANKSOS_BYTES: u64 = 20 * GIB;

/// Supported resizable filesystem types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShrinkFs {
    Ntfs,
    Ext4,
}

impl ShrinkFs {
    /// Identify a resizable filesystem from `lsblk` `FSTYPE`.
    pub fn from_fstype(fstype: &str) -> Option<Self> {
        match fstype.trim().to_ascii_lowercase().as_str() {
            "ntfs" | "ntfs3" => Some(Self::Ntfs),
            "ext4" => Some(Self::Ext4),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ntfs => "ntfs",
            Self::Ext4 => "ext4",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Ntfs => "NTFS",
            Self::Ext4 => "ext4",
        }
    }
}

/// Quick-snap presets for the dual-boot split slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShrinkPreset {
    Balanced,
    MaxThanksOS,
    CompactThanksOS,
}

/// Safe MiB-aligned resize bounds for an eligible partition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShrinkBounds {
    pub source_part: String,
    pub fs_type: ShrinkFs,
    pub old_size_bytes: u64,
    pub old_aligned_bytes: u64,
    pub used_bytes: u64,
    pub min_existing_bytes: u64,
    pub min_thanksos_bytes: u64,
    pub max_thanksos_bytes: u64,
}

impl ShrinkBounds {
    /// Clamp `desired_thanksos_bytes` into `[min_thanksos_bytes, max_thanksos_bytes]` aligned to MiB.
    pub fn clamp_thanksos(&self, desired_thanksos_bytes: u64) -> u64 {
        let aligned = align_nearest_mib(desired_thanksos_bytes);
        aligned.clamp(self.min_thanksos_bytes, self.max_thanksos_bytes)
    }

    /// Compute the MiB-aligned THANKSOS allocation for a quick-snap preset.
    pub fn preset_thanksos(&self, preset: ShrinkPreset) -> u64 {
        match preset {
            ShrinkPreset::CompactThanksOS => self.min_thanksos_bytes,
            ShrinkPreset::MaxThanksOS => self.max_thanksos_bytes,
            ShrinkPreset::Balanced => {
                let mid = self.min_thanksos_bytes + (self.max_thanksos_bytes - self.min_thanksos_bytes) / 2;
                align_down_mib(mid).clamp(self.min_thanksos_bytes, self.max_thanksos_bytes)
            }
        }
    }

    /// Existing partition size corresponding to `thanksos_alloc_bytes`.
    pub fn existing_for_thanksos(&self, thanksos_alloc_bytes: u64) -> u64 {
        let clamped = self.clamp_thanksos(thanksos_alloc_bytes);
        self.old_aligned_bytes.saturating_sub(clamped)
    }

    /// Identify whether `thanksos_alloc_bytes` matches a quick-snap preset (within 1 MiB).
    pub fn active_preset(&self, thanksos_alloc_bytes: u64) -> Option<ShrinkPreset> {
        [ShrinkPreset::Balanced, ShrinkPreset::MaxThanksOS, ShrinkPreset::CompactThanksOS]
            .into_iter()
            .find(|&p| self.preset_thanksos(p).abs_diff(thanksos_alloc_bytes) <= MIB)
    }
}

/// Complete validated MiB-aligned shrink & dual-boot plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShrinkPlan {
    pub source_part: String,
    pub fs_type: ShrinkFs,
    pub old_size_bytes: u64,
    pub new_existing_bytes: u64,
    pub thanksos_alloc_bytes: u64,
    pub resize_cmd_preview: Vec<String>,
}

/// Align `bytes` down to an exact MiB boundary.
pub const fn align_down_mib(bytes: u64) -> u64 {
    (bytes / MIB) * MIB
}

/// Align `bytes` up to an exact MiB boundary (saturating on overflow).
pub const fn align_up_mib(bytes: u64) -> u64 {
    bytes.div_ceil(MIB).saturating_mul(MIB)
}

/// Align `bytes` to the nearest MiB boundary.
pub const fn align_nearest_mib(bytes: u64) -> u64 {
    bytes.saturating_add(MIB / 2) / MIB * MIB
}

/// Safe minimum size for the existing partition: `used_bytes + 10% safety buffer`, at least
/// `16 GiB`, rounded up to an exact MiB boundary.
pub fn min_existing_bytes(used_bytes: u64) -> u64 {
    let buffered = used_bytes.saturating_add(used_bytes.div_ceil(10));
    align_up_mib(buffered.max(MIN_EXISTING_FLOOR_BYTES))
}

/// Bytes consumed by rounding the end of an unaligned partition up to the next 1 MiB boundary
/// (using 512-byte sectors from `lsblk START`). Returns `0` when already 1 MiB-aligned or unknown.
pub fn start_sector_alignment_padding_bytes(start_sector_512: Option<u64>) -> u64 {
    const MIB_SECS_512: u64 = MIB / 512;
    let Some(start) = start_sector_512 else {
        return 0;
    };
    let rem = start % MIB_SECS_512;
    if rem == 0 {
        0
    } else {
        (MIB_SECS_512 - rem) * 512
    }
}

/// Compute safe resize bounds for `part`, rejecting ineligible partitions.
pub fn shrink_bounds(part: &PartInfo) -> Result<ShrinkBounds, String> {
    if part.is_esp {
        return Err(format!("EFI System Partition {} cannot be shrunk", part.path));
    }
    if let Some(m) = &part.mountpoint {
        return Err(format!("Partition {} is currently mounted at {m}; unmount it first", part.path));
    }
    if !part.active_holders.is_empty() {
        return Err(format!(
            "Partition {} is in use by active device mapping(s) ({}); close them first",
            part.path,
            part.active_holders.join(", ")
        ));
    }
    let fs_type = ShrinkFs::from_fstype(&part.fstype).ok_or_else(|| {
        format!(
            "Partition {} has filesystem {:?}; only NTFS and ext4 can be shrunk automatically",
            part.path, part.fstype
        )
    })?;
    if part.size_bytes < MIN_SHRINK_SOURCE_BYTES {
        return Err(format!(
            "Partition {} is {:.1} GiB; at least {:.1} GiB is required to shrink",
            part.path,
            part.size_bytes as f64 / GIB as f64,
            MIN_SHRINK_SOURCE_BYTES as f64 / GIB as f64
        ));
    }
    let used_bytes = part.used_bytes.ok_or_else(|| {
        format!(
            "Used space on {} ({}) is unknown; cannot safely shrink without probing free space",
            part.path,
            fs_type.display_label()
        )
    })?;
    if used_bytes > part.size_bytes {
        return Err(format!(
            "Partition {} reports more used space ({used_bytes} B) than its size ({} B)",
            part.path, part.size_bytes
        ));
    }
    let free_headroom = part.size_bytes.saturating_sub(used_bytes);
    if free_headroom < MIN_THANKSOS_BYTES {
        return Err(format!(
            "Partition {} has only {:.1} GiB free; at least {:.1} GiB free headroom is required",
            part.path,
            free_headroom as f64 / GIB as f64,
            MIN_THANKSOS_BYTES as f64 / GIB as f64
        ));
    }
    let align_pad = start_sector_alignment_padding_bytes(part.start_sector);
    let old_aligned_bytes = align_down_mib(part.size_bytes.saturating_sub(align_pad));
    let min_existing = min_existing_bytes(used_bytes);
    if old_aligned_bytes < min_existing.saturating_add(MIN_THANKSOS_BYTES) {
        return Err(format!(
            "Partition {} needs {:.1} GiB (used + 10% buffer) plus {:.1} GiB for ThanksOS",
            part.path,
            min_existing as f64 / GIB as f64,
            MIN_THANKSOS_BYTES as f64 / GIB as f64
        ));
    }
    let max_thanksos_bytes = align_down_mib(old_aligned_bytes - min_existing);
    Ok(ShrinkBounds {
        source_part: part.path.clone(),
        fs_type,
        old_size_bytes: part.size_bytes,
        old_aligned_bytes,
        used_bytes,
        min_existing_bytes: min_existing,
        min_thanksos_bytes: MIN_THANKSOS_BYTES,
        max_thanksos_bytes,
    })
}

/// True when `part` can be shrunk safely to allocate at least `20 GiB` for ThanksOS.
pub fn is_shrink_eligible(part: &PartInfo) -> bool {
    shrink_bounds(part).is_ok()
}

/// Build the preview command sequence for shrinking `source_part` and creating the ThanksOS
/// partition on its parent disk.
pub fn build_resize_cmd_preview(
    source_part: &str,
    fs_type: ShrinkFs,
    new_existing_bytes: u64,
    thanksos_alloc_bytes: u64,
) -> Vec<String> {
    let new_mib = new_existing_bytes / MIB;
    let thanksos_mib = thanksos_alloc_bytes / MIB;
    let disk = disk_of_partition(source_part).unwrap_or_else(|| "<disk>".into());
    let num = partition_number(source_part).map_or_else(|| "<part>".into(), |n| n.to_string());
    let mut cmds = match fs_type {
        ShrinkFs::Ntfs => vec![
            format!("ntfsresize --no-action --size {new_mib}Mi {source_part}"),
            format!("ntfsresize --force --size {new_mib}Mi {source_part}"),
        ],
        ShrinkFs::Ext4 => vec![
            format!("e2fsck -f -p {source_part}"),
            format!("resize2fs {source_part} {new_mib}M"),
        ],
    };
    cmds.push(format!(
        "sfdisk --no-reread {disk}  # atomically shrink partition {num} to {new_mib}MiB and add {thanksos_mib}MiB ThanksOS partition"
    ));
    cmds
}

/// Validate and construct an exact MiB-aligned [`ShrinkPlan`] given `desired_thanksos_bytes`.
///
/// Strictly rejects allocations below `20 GiB` or shrinks that would leave the existing
/// partition smaller than `used + 10% buffer` (or `16 GiB`).
pub fn shrink_plan(part: &PartInfo, desired_thanksos_bytes: u64) -> Result<ShrinkPlan, String> {
    let bounds = shrink_bounds(part)?;
    let thanksos_alloc_bytes = align_down_mib(desired_thanksos_bytes);
    if thanksos_alloc_bytes < bounds.min_thanksos_bytes {
        return Err(format!(
            "ThanksOS allocation ({:.1} GiB) is below the minimum {:.1} GiB",
            thanksos_alloc_bytes as f64 / GIB as f64,
            bounds.min_thanksos_bytes as f64 / GIB as f64
        ));
    }
    let Some(new_existing_bytes) = bounds.old_aligned_bytes.checked_sub(thanksos_alloc_bytes) else {
        return Err(format!(
            "ThanksOS allocation ({:.1} GiB) exceeds partition {} ({:.1} GiB)",
            thanksos_alloc_bytes as f64 / GIB as f64,
            part.path,
            bounds.old_aligned_bytes as f64 / GIB as f64
        ));
    };
    shrink_plan_exact(part, new_existing_bytes, thanksos_alloc_bytes)
}

/// Validate and construct a [`ShrinkPlan`] from explicit `new_existing_bytes` and
/// `thanksos_alloc_bytes` (used by `validate_plan` and `runner`).
pub fn shrink_plan_exact(
    part: &PartInfo,
    new_existing_bytes: u64,
    thanksos_alloc_bytes: u64,
) -> Result<ShrinkPlan, String> {
    let bounds = shrink_bounds(part)?;
    if !new_existing_bytes.is_multiple_of(MIB) || !thanksos_alloc_bytes.is_multiple_of(MIB) {
        return Err("Shrink sizes must be exact 1 MiB multiples".into());
    }
    if thanksos_alloc_bytes < bounds.min_thanksos_bytes {
        return Err(format!(
            "ThanksOS allocation ({:.1} GiB) must be at least {:.1} GiB",
            thanksos_alloc_bytes as f64 / GIB as f64,
            bounds.min_thanksos_bytes as f64 / GIB as f64
        ));
    }
    if new_existing_bytes < bounds.min_existing_bytes {
        return Err(format!(
            "Existing partition {} cannot shrink to {:.1} GiB (minimum safe size is {:.1} GiB)",
            part.path,
            new_existing_bytes as f64 / GIB as f64,
            bounds.min_existing_bytes as f64 / GIB as f64
        ));
    }
    let total = new_existing_bytes
        .checked_add(thanksos_alloc_bytes)
        .ok_or_else(|| "Partition size sum overflow".to_string())?;
    if total > bounds.old_aligned_bytes {
        return Err(format!(
            "Shrunk size ({:.1} GiB) + ThanksOS ({:.1} GiB) exceeds partition {} ({:.1} GiB)",
            new_existing_bytes as f64 / GIB as f64,
            thanksos_alloc_bytes as f64 / GIB as f64,
            part.path,
            bounds.old_aligned_bytes as f64 / GIB as f64
        ));
    }
    Ok(ShrinkPlan {
        source_part: part.path.clone(),
        fs_type: bounds.fs_type,
        old_size_bytes: part.size_bytes,
        new_existing_bytes,
        thanksos_alloc_bytes,
        resize_cmd_preview: build_resize_cmd_preview(
            &part.path,
            bounds.fs_type,
            new_existing_bytes,
            thanksos_alloc_bytes,
        ),
    })
}

/// Lowest unused partition number (`1..`) on `disk` (matching `sfdisk --append`).
pub fn next_unused_part_num(disk: &DiskInfo) -> u32 {
    let used: Vec<u32> = disk.partitions.iter().filter_map(|p| partition_number(&p.path)).collect();
    (1u32..).find(|n| !used.contains(n)).unwrap_or(1)
}

/// True when MBR `parttype` identifies an extended container partition (`0x05`, `0x0f`, `0x85`).
pub fn is_extended_mbr_parttype(parttype: &str) -> bool {
    matches!(
        parttype.trim().to_ascii_lowercase().as_str(),
        "0x5" | "0x05" | "0xf" | "0x0f" | "0x85" | "5" | "f" | "85"
    )
}

/// Pre-flight MBR (`dos`) checks before shrinking `part` to create a new ThanksOS partition:
/// - Refuses shrinking logical partitions (`>= 5`) on MBR.
/// - Refuses 4-primary MBR disks when all 4 primary slots (`1..=4`) are already used (even when
///   one is an extended container, since space freed after a shrunk primary sits outside the
///   extended partition and cannot take a 5th primary slot; matches `compute_shrink_sfdisk_geom`).
pub fn check_mbr_shrink_eligibility(disk: &DiskInfo, part: &PartInfo, _thanksos_alloc_bytes: u64) -> Result<(), String> {
    if !disk.pttype.eq_ignore_ascii_case("dos") {
        return Ok(());
    }
    if partition_number(&part.path).is_some_and(|n| n >= 5) {
        return Err(format!(
            "Cannot shrink logical partition {} on MBR disk {}: shrink a primary partition or convert to GPT",
            part.path, disk.path
        ));
    }
    let primaries = disk
        .partitions
        .iter()
        .filter(|q| partition_number(&q.path).is_some_and(|n| (1..=4).contains(&n)))
        .count();
    if primaries >= 4 {
        return Err(format!(
            "Cannot create a new partition on MBR disk {}: all 4 primary partition slots are already used",
            disk.path
        ));
    }
    Ok(())
}

fn default_sectorsize() -> u64 {
    512
}

/// One partition entry from `sfdisk -J`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SfdiskPart {
    pub node: String,
    pub start: u64,
    pub size: u64,
    #[serde(default, rename = "type")]
    pub parttype: String,
}

/// Partition table metadata returned by `sfdisk -J`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SfdiskTable {
    pub label: String,
    #[serde(default)]
    pub firstlba: u64,
    #[serde(default)]
    pub lastlba: u64,
    #[serde(default = "default_sectorsize")]
    pub sectorsize: u64,
    #[serde(default)]
    pub partitions: Vec<SfdiskPart>,
}

/// Parse `sfdisk -J` JSON output.
pub fn parse_sfdisk_json(json: &str) -> Result<SfdiskTable, String> {
    #[derive(Deserialize)]
    struct Wrap {
        partitiontable: SfdiskTable,
    }
    let w: Wrap = serde_json::from_str(json).map_err(|e| format!("sfdisk -J parse: {e}"))?;
    Ok(w.partitiontable)
}

/// Exact sector geometry for shrinking `source_part` and placing the new ThanksOS partition right
/// after it on an exact 1 MiB boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShrinkSfdiskGeom {
    pub sectorsize: u64,
    pub new_existing_sectors: u64,
    pub new_start_sector: u64,
    pub create_sectors: u64,
    pub create_mib: u64,
    pub is_gpt: bool,
}

/// Compute explicit 1 MiB-aligned `start=<sector>` and exact requested size after the shrunk
/// partition, refusing to silently create a partition smaller than requested or below minimum.
pub fn compute_shrink_sfdisk_geom(
    table: &SfdiskTable,
    source_part: &str,
    new_existing_bytes: u64,
    thanksos_alloc_bytes: u64,
) -> Result<ShrinkSfdiskGeom, String> {
    let sectorsize = table.sectorsize.max(512);
    if !MIB.is_multiple_of(sectorsize) {
        return Err(format!("Unsupported disk sector size {sectorsize}"));
    }
    let mib_secs = MIB / sectorsize;
    let src = table
        .partitions
        .iter()
        .find(|p| p.node == source_part)
        .ok_or_else(|| format!("Partition {source_part} not found in sfdisk table"))?;

    let is_dos = table.label.eq_ignore_ascii_case("dos");
    let is_gpt = table.label.eq_ignore_ascii_case("gpt");
    if is_dos {
        if partition_number(&src.node).is_some_and(|n| n >= 5) {
            return Err(format!(
                "Cannot shrink logical partition {} on MBR disk automatically",
                src.node
            ));
        }
        let primaries = table
            .partitions
            .iter()
            .filter(|p| partition_number(&p.node).is_some_and(|n| (1..=4).contains(&n)))
            .count();
        if primaries >= 4 {
            return Err("MBR disk already has 4 primary partitions; cannot place new partition after shrunk source".into());
        }
    }

    let new_existing_sectors = new_existing_bytes / sectorsize;
    if new_existing_sectors > src.size {
        return Err(format!(
            "Target shrunk size ({new_existing_sectors} sectors) exceeds {} size ({} sectors)",
            src.node, src.size
        ));
    }
    let shrunk_end = src.start + new_existing_sectors;
    let new_start_sector = shrunk_end.div_ceil(mib_secs) * mib_secs;
    let src_orig_end = src.start + src.size;

    // Never collide with an existing partition following `src` or the GPT backup header.
    let next_start = table
        .partitions
        .iter()
        .filter(|p| p.node != src.node && p.start >= src_orig_end)
        .map(|p| p.start)
        .min()
        .unwrap_or(u64::MAX);
    if let Some(overlap) = table
        .partitions
        .iter()
        .find(|p| p.node != src.node && p.start > src.start && p.start < src_orig_end && !is_extended_mbr_parttype(&p.parttype))
    {
        return Err(format!("Overlapping partition {} detected after {}", overlap.node, src.node));
    }
    let last_usable = if is_gpt && table.lastlba > 0 { table.lastlba + 1 } else { u64::MAX };
    let end_limit = src_orig_end.min(next_start).min(last_usable);
    let avail_secs = end_limit.saturating_sub(new_start_sector);
    let avail_mib = avail_secs / mib_secs;
    let req_mib = thanksos_alloc_bytes / MIB;

    if avail_mib < req_mib || avail_mib * MIB < MIN_THANKSOS_BYTES || avail_mib * MIB < MIN_ROOT_PART_BYTES {
        return Err(format!(
            "Insufficient aligned space after shrinking {}: {} MiB available at sector {new_start_sector}, {} MiB requested (minimum {} MiB)",
            src.node, avail_mib, req_mib, MIN_THANKSOS_BYTES / MIB
        ));
    }
    let create_mib = req_mib;
    let create_sectors = create_mib * mib_secs;

    Ok(ShrinkSfdiskGeom {
        sectorsize,
        new_existing_sectors,
        new_start_sector,
        create_sectors,
        create_mib,
        is_gpt,
    })
}

fn replace_unquoted_size(line: &str, new_sectors: u64) -> Option<String> {
    let bytes = line.as_bytes();
    let mut in_quotes = false;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            in_quotes = !in_quotes;
            i += 1;
            continue;
        }
        if !in_quotes && line[i..].starts_with("size=") {
            // Ensure token boundary (`start=..., size=...` or start of fields)
            let prev_ok = i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b',' | b':');
            if prev_ok {
                let mut j = i + 5;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let digits_start = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j > digits_start {
                    return Some(format!("{}size={}{}", &line[..i], new_sectors, &line[j..]));
                }
            }
        }
        i += 1;
    }
    None
}

/// Rewrite an `sfdisk -d` dump into a `--no-act` simulation script that shrinks `source_part` and
/// appends the new ThanksOS partition at `geom.new_start_sector`.
pub fn build_sfdisk_noact_script(dump: &str, source_part: &str, geom: &ShrinkSfdiskGeom) -> Result<String, String> {
    let mut out = Vec::new();
    let mut matched = false;
    for raw in dump.lines() {
        let trimmed = raw.trim_start();
        let is_src = trimmed
            .strip_prefix(source_part)
            .is_some_and(|rest| rest.starts_with(':') || rest.starts_with(" :"));
        if is_src {
            let replaced = replace_unquoted_size(raw, geom.new_existing_sectors)
                .ok_or_else(|| format!("Could not locate size= field for {source_part} in sfdisk dump"))?;
            out.push(replaced);
            matched = true;
        } else {
            out.push(raw.to_string());
        }
    }
    if !matched {
        return Err(format!("Partition {source_part} missing from sfdisk -d output"));
    }
    if geom.is_gpt {
        out.push(format!(
            "start={}, size={}, type={}, name=\"ThanksOS\"",
            geom.new_start_sector,
            geom.create_sectors,
            LINUX_PARTTYPE.to_ascii_uppercase()
        ));
    } else {
        out.push(format!(
            "start={}, size={}, type=83",
            geom.new_start_sector, geom.create_sectors
        ));
    }
    Ok(out.join("\n") + "\n")
}

/// Verify `sfdisk --no-act` output actually created one more partition and did not hit MBR's
/// `"All partitions used."` silent no-op.
pub fn verify_sfdisk_noact_output(stdout: &str, expected_old_count: usize) -> Result<(), String> {
    if stdout.contains("All partitions used") {
        return Err("Partition table rejected new partition: All partitions used".into());
    }
    let created = stdout.lines().filter(|l| l.contains("Created a new partition")).count();
    if created != expected_old_count + 1 {
        return Err(format!(
            "sfdisk --no-act created {created} partitions, expected {} (old {expected_old_count} + 1)",
            expected_old_count + 1
        ));
    }
    Ok(())
}

/// Locate the newly created partition device path from `sfdisk -J` before/after snapshots.
/// Requires an exact, unambiguous match on start sector, sector count, and (when provided)
/// partition number; never blindly falls back to an unrelated unfamiliar partition node.
pub fn find_new_sfdisk_partition(
    before: &SfdiskTable,
    after: &SfdiskTable,
    new_start_sector: u64,
    expected_sectors: u64,
    expected_part_num: Option<u32>,
) -> Option<String> {
    let old_nodes: std::collections::HashSet<&str> = before.partitions.iter().map(|p| p.node.as_str()).collect();
    let matches: Vec<&SfdiskPart> = after
        .partitions
        .iter()
        .filter(|p| !old_nodes.contains(p.node.as_str()))
        .filter(|p| p.start == new_start_sector && p.size == expected_sectors)
        .filter(|p| match expected_part_num {
            Some(want) => partition_number(&p.node) == Some(want),
            None => partition_number(&p.node).is_some(),
        })
        .collect();
    if matches.len() == 1 {
        Some(matches[0].node.clone())
    } else {
        None
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/shrink__tests.rs"]
mod tests;
