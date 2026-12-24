//! The bitmaps that the hub's compositor paints into shared memory.

use std::os::fd::{AsRawFd, OwnedFd};

use crate::ipc_types::Gfx_SharedImage;

/// `Gfx::BitmapFormat` values with red in the low byte; the other two have blue there.
const RGBX8888: u32 = 3;
const RGBA8888: u32 = 4;

/// One shared bitmap, mapped for reading.
pub struct BackingStore {
    pixels: *const u32,
    width: usize,
    height: usize,
    red_first: bool,
}

impl BackingStore {
    pub fn map(image: Gfx_SharedImage) -> std::io::Result<Self> {
        let fd: OwnedFd = image.file.0;
        let width = usize::try_from(image.width).map_err(std::io::Error::other)?;
        let height = usize::try_from(image.height).map_err(std::io::Error::other)?;
        let length = width.checked_mul(height).and_then(|pixels| pixels.checked_mul(4));
        // SAFETY: `stat` is plain data that fstat fills in.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: A descriptor that we own and a `stat` of our own.
        if unsafe { libc::fstat(fd.as_raw_fd(), &mut stat) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        // Reading past the end of the file behind a mapping kills the process, so check the size first.
        let Some(length) = length.filter(|&length| length > 0 && length as i64 <= stat.st_size) else {
            return Err(std::io::Error::other("the bitmap is smaller than its size says"));
        };
        // SAFETY: A new read-only mapping of a descriptor that we own.
        let pixels = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if pixels == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        let red_first = matches!(image.format, RGBX8888 | RGBA8888);
        Ok(Self {
            pixels: pixels.cast(),
            width,
            height,
            red_first,
        })
    }

    fn pixels(&self) -> &[u32] {
        // SAFETY: The mapping holds width * height pixels, is page aligned and lives as long as `self`.
        // The compositor does not paint into a bitmap between presenting it and getting it back.
        unsafe { std::slice::from_raw_parts(self.pixels, self.width * self.height) }
    }

    /// Copies the painted area (`width` x `height`, which may be smaller than the bitmap) into `target`,
    /// a canvas of `stride` pixels per row, with its top left corner at (`x`, `y`), cut to `clip`.
    pub fn blit(
        &self,
        size: (i32, i32),
        target: &mut [u32],
        stride: usize,
        x: i32,
        y: i32,
        clip: (i32, i32),
    ) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };
        let cut = |painted: i32, limit: i32, own: usize| (painted.min(limit).max(0) as usize).min(own);
        let width = cut(size.0, clip.0, self.width).min(stride.saturating_sub(x));
        let height = cut(size.1, clip.1, self.height);
        let rows = self.pixels().chunks_exact(self.width).take(height);
        for (row, target_row) in rows.zip(target.chunks_exact_mut(stride).skip(y)) {
            let target_row = &mut target_row[x..x + width];
            if self.red_first {
                for (to, &from) in target_row.iter_mut().zip(row) {
                    *to = (from & 0xFF00_FF00) | (from.rotate_right(16) & 0x00FF_00FF);
                }
            } else {
                target_row.copy_from_slice(&row[..width]);
            }
        }
    }
}

impl Drop for BackingStore {
    fn drop(&mut self) {
        // SAFETY: The mapping made in `map`, which nothing borrows any more.
        unsafe { libc::munmap(self.pixels.cast_mut().cast(), self.width * self.height * 4) };
    }
}
