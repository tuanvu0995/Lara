//! A view's picture. The engine writes it into shared memory; what changed is copied out as soon as it is
//! announced, so drawing never reads memory that the engine is writing.

use std::io;
use std::os::fd::{AsRawFd, OwnedFd};

/// The largest side of a picture that is taken.
const SIDE_MAX: i32 = 8192;

pub struct Surface {
    shared: *const u32,
    width: usize,
    height: usize,
    /// The picture as last announced, `0xAARRGGBB`.
    pixels: Vec<u32>,
    painted: bool,
}

impl Surface {
    pub fn map(fd: &OwnedFd, width: i32, height: i32) -> io::Result<Self> {
        if !(1..=SIDE_MAX).contains(&width) || !(1..=SIDE_MAX).contains(&height) {
            return Err(io::Error::other("a picture of impossible size"));
        }
        let (width, height) = (width as usize, height as usize);
        let length = width * height * 4;
        // SAFETY: `stat` is plain data that fstat fills in.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: A descriptor that we own and a `stat` of our own.
        if unsafe { libc::fstat(fd.as_raw_fd(), &mut stat) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // Reading past the end of the file behind a mapping kills the process, so check the size first.
        if (stat.st_size as u64) < length as u64 {
            return Err(io::Error::other("the picture is smaller than its size says"));
        }
        // SAFETY: A new read-only mapping of a descriptor that we own.
        let shared = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if shared == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            shared: shared.cast(),
            width,
            height,
            pixels: vec![0xFFFF_FFFF; width * height],
            painted: false,
        })
    }

    /// Takes over the changed rectangle (`x`, `y`, width, height), cut to the picture, which it returns.
    pub fn update(&mut self, [x, y, width, height]: [i32; 4]) -> [i32; 4] {
        self.painted = true;
        let clamp = |value: i32, limit: usize| (value.max(0) as usize).min(limit);
        let (left, top) = (clamp(x, self.width), clamp(y, self.height));
        let right = clamp(x.saturating_add(width), self.width);
        let bottom = clamp(y.saturating_add(height), self.height);
        for row in top..bottom {
            let start = row * self.width + left;
            // SAFETY: Inside the mapping, which holds width * height pixels; the engine writes it only
            // between our answer to the last frame and its next announcement.
            let from =
                unsafe { std::slice::from_raw_parts(self.shared.add(start), right.saturating_sub(left)) };
            self.pixels[start..start + from.len()].copy_from_slice(from);
        }
        [left, top, right.saturating_sub(left), bottom.saturating_sub(top)].map(|value| value as i32)
    }

    /// Draws the picture into `target`, a canvas of `stride` pixels per row, with its top left corner at
    /// (`x`, `y`), cut to `clip`. Nothing before the first frame.
    pub fn blit(&self, target: &mut [u32], stride: usize, x: i32, y: i32, clip: (i32, i32)) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };
        if !self.painted {
            return;
        }
        let width = (clip.0.max(0) as usize)
            .min(self.width)
            .min(stride.saturating_sub(x));
        let height = (clip.1.max(0) as usize).min(self.height);
        let rows = self.pixels.chunks_exact(self.width).take(height);
        for (row, target_row) in rows.zip(target.chunks_exact_mut(stride).skip(y)) {
            target_row[x..x + width].copy_from_slice(&row[..width]);
        }
    }
}

impl Surface {
    /// Draws the part `[x, y, width, height]` of the picture like `blit`, the picture's corner at
    /// (`left`, `top`) of `target`, cut to `clip`.
    pub fn blit_part(
        &self,
        target: &mut [u32],
        stride: usize,
        (left, top): (i32, i32),
        clip: (i32, i32),
        [x, y, width, height]: [i32; 4],
    ) {
        let (Ok(left), Ok(top)) = (usize::try_from(left), usize::try_from(top)) else {
            return;
        };
        if !self.painted {
            return;
        }
        let clamp = |value: i32, limit: usize| (value.max(0) as usize).min(limit);
        let right_limit = clamp(clip.0, self.width).min(stride.saturating_sub(left));
        let bottom_limit = clamp(clip.1, self.height);
        let (x0, y0) = (clamp(x, right_limit), clamp(y, bottom_limit));
        let x1 = clamp(x.saturating_add(width), right_limit);
        let y1 = clamp(y.saturating_add(height), bottom_limit);
        for row in y0..y1 {
            let from = &self.pixels[row * self.width + x0..row * self.width + x1];
            let at = (top + row) * stride + left + x0;
            if let Some(to) = target.get_mut(at..at + from.len()) {
                to.copy_from_slice(from);
            }
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: The mapping made in `map`, which nothing borrows any more.
        unsafe { libc::munmap(self.shared.cast_mut().cast(), self.width * self.height * 4) };
    }
}
