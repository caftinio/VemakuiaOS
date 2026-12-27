//! Paint the ThanksOS 3×3 boot emblem straight into a Linux framebuffer device (`/dev/fbN`).
//!
//! Used from the initramfs (`init-top`, and udev on every new framebuffer while the GPU driver
//! takes over), where there is no display server, no DRM master and no Plymouth. The painter maps
//! the visible page, writes the emblem, pans the display so deferred-I/O drivers flush, unmaps and
//! exits. The pixels stay on screen: nothing is restored on exit, and the console is never
//! touched (fbcon's deferred takeover keeps waiting for console output that never comes).
//!
//! The mapping is shared with the kernel, the console and any other process that maps the
//! device, so no Rust reference to it is ever made: rows are rendered into owned memory
//! ([`thanksos_bootlogo::Rows`]) and copied with bounds-checked volatile writes ([`Mapping::write`]).

use thanksos_bootlogo::{Channel, Logo, PaintError, PixelFormat};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

/// `FBIOGET_VSCREENINFO`
pub const FBIOGET_VSCREENINFO: libc::c_ulong = 0x4600;
/// `FBIOGET_FSCREENINFO`
pub const FBIOGET_FSCREENINFO: libc::c_ulong = 0x4602;
/// `FBIOPAN_DISPLAY`
pub const FBIOPAN_DISPLAY: libc::c_ulong = 0x4606;
/// `FB_TYPE_PACKED_PIXELS`
pub const FB_TYPE_PACKED_PIXELS: u32 = 0;
/// `FB_VISUAL_TRUECOLOR`
pub const FB_VISUAL_TRUECOLOR: u32 = 2;

/// `struct fb_bitfield`
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FbBitfield {
    pub offset: u32,
    pub length: u32,
    pub msb_right: u32,
}

/// `struct fb_var_screeninfo` (`<linux/fb.h>`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FbVarScreeninfo {
    pub xres: u32,
    pub yres: u32,
    pub xres_virtual: u32,
    pub yres_virtual: u32,
    pub xoffset: u32,
    pub yoffset: u32,
    pub bits_per_pixel: u32,
    pub grayscale: u32,
    pub red: FbBitfield,
    pub green: FbBitfield,
    pub blue: FbBitfield,
    pub transp: FbBitfield,
    pub nonstd: u32,
    pub activate: u32,
    pub height: u32,
    pub width: u32,
    pub accel_flags: u32,
    pub pixclock: u32,
    pub left_margin: u32,
    pub right_margin: u32,
    pub upper_margin: u32,
    pub lower_margin: u32,
    pub hsync_len: u32,
    pub vsync_len: u32,
    pub sync: u32,
    pub vmode: u32,
    pub rotate: u32,
    pub colorspace: u32,
    pub reserved: [u32; 4],
}

/// `struct fb_fix_screeninfo` (`<linux/fb.h>`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FbFixScreeninfo {
    pub id: [u8; 16],
    pub smem_start: libc::c_ulong,
    pub smem_len: u32,
    pub type_: u32,
    pub type_aux: u32,
    pub visual: u32,
    pub xpanstep: u16,
    pub ypanstep: u16,
    pub ywrapstep: u16,
    pub line_length: u32,
    pub mmio_start: libc::c_ulong,
    pub mmio_len: u32,
    pub accel: u32,
    pub capabilities: u16,
    pub reserved: [u16; 2],
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<FbVarScreeninfo>() == 160);
    assert!(std::mem::size_of::<FbFixScreeninfo>() == 80);
};

/// Where and how to paint inside the mapped framebuffer memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FbLayout {
    /// Visible width / height.
    pub width: u32,
    pub height: u32,
    /// Bytes per row (`line_length`).
    pub stride: usize,
    /// Byte offset of the visible page's pixel (0, 0) (`yoffset`/`xoffset` panning).
    pub offset: usize,
    /// Bytes to map.
    pub map_len: usize,
    pub format: PixelFormat,
}

/// Errors with a short human message.
#[derive(Debug)]
pub enum SplashError {
    Io(&'static str, io::Error),
    Unsupported(String),
    Paint(PaintError),
}

impl std::fmt::Display for SplashError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SplashError::Io(what, e) => write!(f, "{what}: {e}"),
            SplashError::Unsupported(s) => write!(f, "unsupported framebuffer: {s}"),
            SplashError::Paint(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SplashError {}

fn channel(b: FbBitfield) -> Result<Channel, SplashError> {
    if b.length > 8 || b.offset > 31 || b.msb_right != 0 {
        return Err(SplashError::Unsupported(format!("channel offset {} length {}", b.offset, b.length)));
    }
    Ok(Channel { offset: b.offset as u8, length: b.length as u8 })
}

fn unsupported<T>(s: impl Into<String>) -> Result<T, SplashError> {
    Err(SplashError::Unsupported(s.into()))
}

/// Check the device description and work out the painting layout. Every size is checked: the
/// visible page must lie inside the virtual page (panning included), no row may cross into the
/// next scanline, and the whole page must lie inside the device memory the driver reports
/// (`smem_len`; a driver that reports none is refused rather than guessed).
pub fn layout(var: &FbVarScreeninfo, fix: &FbFixScreeninfo) -> Result<FbLayout, SplashError> {
    if fix.type_ != FB_TYPE_PACKED_PIXELS {
        return unsupported(format!("type {} (packed pixels needed)", fix.type_));
    }
    if fix.visual != FB_VISUAL_TRUECOLOR {
        return unsupported(format!("visual {} (truecolor needed)", fix.visual));
    }
    if var.grayscale != 0 || var.nonstd != 0 {
        return unsupported("grayscale or non-standard pixels");
    }
    if var.bits_per_pixel > 32 {
        return unsupported(format!("{} bits per pixel", var.bits_per_pixel));
    }
    let format = PixelFormat {
        bits_per_pixel: var.bits_per_pixel as u8,
        red: channel(var.red)?,
        green: channel(var.green)?,
        blue: channel(var.blue)?,
        transp: channel(var.transp)?,
    };
    let Some(bpp) = format.bytes_per_pixel().filter(|_| format.is_valid()) else {
        return unsupported(format!("{} bits per pixel layout", var.bits_per_pixel));
    };
    if var.xres == 0 || var.yres == 0 {
        return unsupported("no visible area");
    }
    if fix.smem_len == 0 {
        return unsupported("the driver reports no framebuffer memory size");
    }
    let stride = fix.line_length as usize;
    let geometry = || format!(
        "{}x{} at +{}+{} in {}x{}, line length {}, memory {}",
        var.xres, var.yres, var.xoffset, var.yoffset, var.xres_virtual, var.yres_virtual, fix.line_length, fix.smem_len
    );
    // the visible window inside the virtual page
    let x_end = var.xoffset.checked_add(var.xres);
    let y_end = var.yoffset.checked_add(var.yres);
    if x_end.is_none_or(|e| e > var.xres_virtual) || y_end.is_none_or(|e| e > var.yres_virtual) {
        return unsupported(format!("visible page outside the virtual page: {}", geometry()));
    }
    // one visible row, panning included, inside one scanline
    let row_bytes = (var.xres as usize).checked_mul(bpp);
    let x_off = (var.xoffset as usize).checked_mul(bpp);
    let row_end = x_end.and_then(|e| (e as usize).checked_mul(bpp));
    let (Some(row_bytes), Some(x_off), Some(row_end)) = (row_bytes, x_off, row_end) else {
        return unsupported(format!("size overflow: {}", geometry()));
    };
    if row_end > stride {
        return unsupported(format!("a row crosses into the next scanline: {}", geometry()));
    }
    let offset = (var.yoffset as usize).checked_mul(stride).and_then(|o| o.checked_add(x_off));
    let end = offset.and_then(|o| thanksos_bootlogo::span_bytes(stride, var.yres, row_bytes).and_then(|s| o.checked_add(s)));
    let map_len = fix.smem_len as usize;
    match (offset, end) {
        (Some(offset), Some(end)) if end <= map_len && map_len <= isize::MAX as usize => {
            Ok(FbLayout { width: var.xres, height: var.yres, stride, offset, map_len, format })
        }
        (_, Some(end)) => unsupported(format!("visible page ends at byte {end}, framebuffer has {map_len}")),
        _ => unsupported(format!("size overflow: {}", geometry())),
    }
}

/// Painting options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Fill the visible area with the background first.
    pub clear: bool,
    /// Integer zoom; `None` = automatic from the visible size.
    pub scale: Option<u32>,
}

impl Default for Options {
    fn default() -> Self {
        Options { clear: true, scale: None }
    }
}

/// The emblem the painter puts on this layout.
pub fn logo_for(l: &FbLayout, opts: &Options) -> Logo {
    match opts.scale {
        Some(s) => Logo::with_scale(l.width, l.height, s),
        None => Logo::for_screen(l.width, l.height),
    }
}

/// A shared, writable mapping of a file or device; unmapped on drop (the pixels stay). It
/// hands out no slices: other parties can access the same memory at any time, which a Rust
/// reference would not allow. Writes go through [`Mapping::write`].
pub struct Mapping {
    ptr: NonNull<u8>,
    len: usize,
}

impl Mapping {
    /// `mmap(len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0)`.
    pub fn map(file: &File, len: usize) -> io::Result<Mapping> {
        if len == 0 || len > isize::MAX as usize {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "mapping length out of range"));
        }
        // SAFETY: a fresh shared mapping of `len` bytes of an open fd; checked for MAP_FAILED.
        let p = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if p == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let Some(ptr) = NonNull::new(p.cast::<u8>()) else {
            return Err(io::Error::other("mmap returned a null address"));
        };
        Ok(Mapping { ptr, len })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Copy `src` to byte `offset` of the mapping with volatile stores (aligned 8-byte words in
    /// the middle, single bytes at the edges), after checking the range lies inside it.
    pub fn write(&mut self, offset: usize, src: &[u8]) -> Result<(), SplashError> {
        let end = offset.checked_add(src.len()).filter(|e| *e <= self.len);
        if end.is_none() {
            return Err(SplashError::Paint(PaintError::BufferTooSmall { needed: offset.saturating_add(src.len()), have: self.len }));
        }
        // SAFETY: `offset + src.len() <= len` (checked above) and the mapping is `len` bytes of
        // readable and writable memory for the lifetime of `self`, so `dst..dst + src.len()` is
        // inside it; `len <= isize::MAX` (checked in `map`) keeps `add` in bounds.
        unsafe { write_volatile_bytes(self.ptr.as_ptr().add(offset), src) };
        Ok(())
    }
}

/// Volatile copy into memory that other parties may access (device or shared memory).
///
/// # Safety
/// `dst..dst + src.len()` must be valid for writes, and must not overlap `src`.
unsafe fn write_volatile_bytes(dst: *mut u8, src: &[u8]) {
    let mut i = 0;
    // leading bytes up to an 8-byte boundary
    while i < src.len() && !(dst as usize + i).is_multiple_of(8) {
        // SAFETY: i < src.len(), inside the range the caller guarantees.
        unsafe { std::ptr::write_volatile(dst.add(i), src[i]) };
        i += 1;
    }
    // aligned 8-byte words
    while i + 8 <= src.len() {
        let mut w = [0u8; 8];
        w.copy_from_slice(&src[i..i + 8]);
        // SAFETY: `dst + i` is 8-byte aligned (loop above) and `i + 8 <= src.len()`.
        unsafe { std::ptr::write_volatile(dst.add(i).cast::<u64>(), u64::from_ne_bytes(w)) };
        i += 8;
    }
    while i < src.len() {
        // SAFETY: i < src.len().
        unsafe { std::ptr::write_volatile(dst.add(i), src[i]) };
        i += 1;
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: unmapping exactly the region `map` created.
        unsafe {
            libc::munmap(self.ptr.as_ptr().cast(), self.len);
        }
    }
}

/// Paint into a mapping laid out as `l`: each visible row is rendered in owned memory and its
/// changed byte ranges are copied into the mapping.
pub fn paint_mapping(map: &mut Mapping, l: &FbLayout, opts: &Options) -> Result<Logo, SplashError> {
    if map.len() < l.map_len {
        return Err(SplashError::Paint(PaintError::BufferTooSmall { needed: l.map_len, have: map.len() }));
    }
    let logo = logo_for(l, opts);
    let rows = thanksos_bootlogo::Rows::new(l.width, l.height, &l.format, &logo, opts.clear).map_err(SplashError::Paint)?;
    for y in 0..l.height {
        // y < height: inside the page `layout` checked against the mapping
        let row_off = (y as usize).checked_mul(l.stride).and_then(|o| o.checked_add(l.offset)).ok_or(SplashError::Paint(PaintError::TooLarge))?;
        let (src, spans) = rows.row(y);
        for (a, b) in spans {
            map.write(row_off + a, &src[a..b])?;
        }
    }
    Ok(logo)
}

/// Map `file` with the given device description and paint (the part shared by the real device
/// path and the tests, which use a plain file as fake framebuffer memory).
pub fn paint_file(file: &File, var: &FbVarScreeninfo, fix: &FbFixScreeninfo, opts: &Options) -> Result<(FbLayout, Logo), SplashError> {
    let l = layout(var, fix)?;
    let mut map = Mapping::map(file, l.map_len).map_err(|e| SplashError::Io("mmap", e))?;
    let logo = paint_mapping(&mut map, &l, opts)?;
    Ok((l, logo))
}

/// `/dev/fb0` from `fb0` (udev `%k`) or an absolute device path.
pub fn device_path(arg: &str) -> Option<PathBuf> {
    if let Some(n) = arg.strip_prefix("fb") {
        if !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()) {
            return Some(PathBuf::from(format!("/dev/{arg}")));
        }
        return None;
    }
    let p = Path::new(arg);
    (p.is_absolute() && !arg.contains("/../") && !arg.ends_with("/..")).then(|| p.to_path_buf())
}

/// Paint a real framebuffer device and pan it so deferred-I/O drivers flush at once.
pub fn paint_device(path: &Path, opts: &Options) -> Result<(FbLayout, Logo), SplashError> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOCTTY)
        .open(path)
        .map_err(|e| SplashError::Io("open", e))?;
    let fd = file.as_raw_fd();
    let mut var = FbVarScreeninfo::default();
    let mut fix = FbFixScreeninfo::default();
    // SAFETY: both ioctls fill a struct of exactly the kernel's layout (size asserted above).
    if unsafe { libc::ioctl(fd, FBIOGET_VSCREENINFO as _, &mut var as *mut FbVarScreeninfo) } < 0 {
        return Err(SplashError::Io("FBIOGET_VSCREENINFO", io::Error::last_os_error()));
    }
    // SAFETY: see above.
    if unsafe { libc::ioctl(fd, FBIOGET_FSCREENINFO as _, &mut fix as *mut FbFixScreeninfo) } < 0 {
        return Err(SplashError::Io("FBIOGET_FSCREENINFO", io::Error::last_os_error()));
    }
    let out = paint_file(&file, &var, &fix, opts)?;
    // Same offsets as now: no visible move, but drivers with deferred I/O (DRM fbdev emulation)
    // push the damaged pages to the scanout immediately. Failure is harmless (no panning support).
    // SAFETY: FBIOPAN_DISPLAY reads a `fb_var_screeninfo`.
    let _ = unsafe { libc::ioctl(fd, FBIOPAN_DISPLAY as _, &mut var as *mut FbVarScreeninfo) };
    Ok(out)
}

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
