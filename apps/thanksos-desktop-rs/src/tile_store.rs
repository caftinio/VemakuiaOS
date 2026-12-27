//! Compact storage for one clean-desktop tile (the pixels under icons, labels and the rubber band).
//!
//! A 4K desktop keeps hundreds of these tiles, so how each one is stored decides most of the
//! daemon's heap: a solid-colour wallpaper needs one pixel per tile, an opaque picture three bytes
//! per pixel, and only a tile that really holds non-opaque pixels keeps the full BGRA copy. Every
//! form gives back exactly the bytes it took.

/// How a tile's pixels are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TilePx {
    /// Every pixel is this BGRA value.
    Solid([u8; 4]),
    /// Every pixel has alpha 255: B, G, R per pixel.
    Bgr(Vec<u8>),
    /// Anything else: the exact BGRA bytes.
    Bgra(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanTile {
    w: u32,
    h: u32,
    px: TilePx,
}

/// The pixel `(x, y)` of a BGRA surface `stride_px` pixels wide.
#[inline]
fn at(stride_px: usize, x: usize, y: usize) -> usize {
    (y * stride_px + x) * 4
}

impl CleanTile {
    /// Take the `w × h` rectangle at `(x0, y0)` of a BGRA surface `stride_px` pixels wide.
    pub fn capture(src: &[u8], stride_px: usize, x0: usize, y0: usize, w: u32, h: u32) -> Self {
        let (wu, hu) = (w as usize, h as usize);
        if wu == 0 || hu == 0 {
            return Self { w, h, px: TilePx::Bgra(Vec::new()) };
        }
        let first: [u8; 4] = src[at(stride_px, x0, y0)..at(stride_px, x0, y0) + 4]
            .try_into()
            .unwrap_or([0; 4]);
        let mut solid = true;
        let mut opaque = true;
        for y in y0..y0 + hu {
            let row = &src[at(stride_px, x0, y)..at(stride_px, x0, y) + wu * 4];
            for p in row.as_chunks::<4>().0.iter() {
                solid &= *p == first;
                opaque &= p[3] == 255;
            }
            if !solid && !opaque {
                break;
            }
        }
        let px = if solid {
            TilePx::Solid(first)
        } else if opaque {
            let mut v = Vec::with_capacity(wu * hu * 3);
            for y in y0..y0 + hu {
                let row = &src[at(stride_px, x0, y)..at(stride_px, x0, y) + wu * 4];
                for p in row.as_chunks::<4>().0.iter() {
                    v.extend_from_slice(&p[..3]);
                }
            }
            TilePx::Bgr(v)
        } else {
            let mut v = Vec::with_capacity(wu * hu * 4);
            for y in y0..y0 + hu {
                v.extend_from_slice(&src[at(stride_px, x0, y)..at(stride_px, x0, y) + wu * 4]);
            }
            TilePx::Bgra(v)
        };
        Self { w, h, px }
    }

    pub fn width(&self) -> u32 {
        self.w
    }

    pub fn height(&self) -> u32 {
        self.h
    }

    /// Bytes of pixel data this tile keeps on the heap.
    pub fn heap_bytes(&self) -> usize {
        match &self.px {
            TilePx::Solid(_) => 0,
            TilePx::Bgr(v) | TilePx::Bgra(v) => v.capacity(),
        }
    }

    /// Write row `row`, pixels `col..col + dst.len() / 4`, into `dst` (BGRA).
    pub fn read_span(&self, row: usize, col: usize, dst: &mut [u8]) {
        let n = dst.len() / 4;
        let i = row * self.w as usize + col;
        match &self.px {
            TilePx::Solid(c) => {
                for d in dst.as_chunks_mut::<4>().0.iter_mut() {
                    d.copy_from_slice(c);
                }
            }
            TilePx::Bgr(v) => {
                for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(v[i * 3..(i + n) * 3].as_chunks::<3>().0.iter()) {
                    d[..3].copy_from_slice(s);
                    d[3] = 255;
                }
            }
            TilePx::Bgra(v) => dst.copy_from_slice(&v[i * 4..(i + n) * 4]),
        }
    }

    /// Store `src` (BGRA) as row `row`, pixels `col..col + src.len() / 4`. A solid tile that gets a
    /// different pixel, or an opaque one that gets a non-opaque pixel, widens to the next form.
    pub fn write_span(&mut self, row: usize, col: usize, src: &[u8]) {
        let n = src.len() / 4;
        let i = row * self.w as usize + col;
        let src_opaque = || src.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
        if let TilePx::Solid(c) = self.px {
            if src.as_chunks::<4>().0.iter().all(|p| *p == c) {
                return;
            }
            let count = self.w as usize * self.h as usize;
            self.px = if c[3] == 255 && src_opaque() {
                TilePx::Bgr(c[..3].repeat(count))
            } else {
                TilePx::Bgra(c.repeat(count))
            };
        }
        if let TilePx::Bgr(v) = &self.px {
            if !src_opaque() {
                let mut full = Vec::with_capacity(v.len() / 3 * 4);
                for s in v.as_chunks::<3>().0.iter() {
                    full.extend_from_slice(s);
                    full.push(255);
                }
                self.px = TilePx::Bgra(full);
            }
        }
        match &mut self.px {
            TilePx::Solid(_) => {}
            TilePx::Bgr(v) => {
                for (d, s) in v[i * 3..(i + n) * 3].as_chunks_mut::<3>().0.iter_mut().zip(src.as_chunks::<4>().0.iter()) {
                    d.copy_from_slice(&s[..3]);
                }
            }
            TilePx::Bgra(v) => v[i * 4..(i + n) * 4].copy_from_slice(src),
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/tile_store__tests.rs"]
mod tests;
