use std::{ffi::c_void, io, os::fd::OwnedFd, ptr::NonNull};

use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use tracing::error;

use crate::{
    frame::Rect,
    qemu::{ScanoutMap, ScanoutOwned, Update},
};

// pixman format codes for the 32-bit layouts that match XRGB8888 in memory.
const PIXMAN_X8R8G8B8: u32 = 0x2002_0888;
const PIXMAN_A8R8G8B8: u32 = 0x2002_8888;

const BYTES_PER_PIXEL: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unsupported guest pixel format {format:#010x}")]
    UnsupportedFormat { format: u32 },
    #[error(
        "guest scanout of {width}x{height} with stride {stride} needs {needed} bytes, got {got}"
    )]
    TooSmall {
        width: u32,
        height: u32,
        stride: u32,
        needed: usize,
        got: usize,
    },
    #[error("failed to map guest scanout memory")]
    Map(#[source] io::Error),
}

fn check_format(format: u32) -> Result<(), Error> {
    match format {
        PIXMAN_X8R8G8B8 | PIXMAN_A8R8G8B8 => Ok(()),
        format => Err(Error::UnsupportedFormat { format }),
    }
}

/// Bytes needed for `height` rows of `width` pixels, `stride` bytes apart.
fn needed_bytes(width: u32, height: u32, stride: u32) -> usize {
    match height {
        0 => 0,
        height => (height as usize - 1) * stride as usize + width as usize * BYTES_PER_PIXEL,
    }
}

/// A read-only shared mapping of guest framebuffer memory.
struct Mapping {
    address: NonNull<c_void>,
    length: usize,
    offset: usize,
}

impl Mapping {
    fn new(fd: &OwnedFd, offset: usize, length: usize) -> Result<Self, Error> {
        let mapped_length = offset + length;
        // SAFETY: a fresh shared read-only mapping chosen by the kernel; it is
        // only read through `bytes` and unmapped exactly once in `drop`.
        let address = unsafe {
            mmap(
                std::ptr::null_mut(),
                mapped_length,
                ProtFlags::READ,
                MapFlags::SHARED,
                fd,
                0,
            )
        }
        .map_err(|errno| Error::Map(errno.into()))?;
        let address = NonNull::new(address).ok_or(Error::Map(io::ErrorKind::Other.into()))?;
        Ok(Self {
            address,
            length: mapped_length,
            offset,
        })
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: the mapping is `length` bytes long and lives as long as `self`.
        let all = unsafe { std::slice::from_raw_parts(self.address.as_ptr().cast(), self.length) };
        &all[self.offset..]
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: `address` and `length` describe the mapping made in `new`.
        if let Err(errno) = unsafe { munmap(self.address.as_ptr(), self.length) } {
            error!(%errno, "failed to unmap guest scanout memory");
        }
    }
}

enum Pixels {
    Owned(Vec<u8>),
    Mapped(Mapping),
}

/// The guest's current framebuffer, in XRGB8888.
pub struct Surface {
    width: u32,
    height: u32,
    stride: u32,
    pixels: Pixels,
}

impl Surface {
    pub fn from_owned(scanout: ScanoutOwned) -> Result<Self, Error> {
        check_format(scanout.pixman_format)?;
        let needed = needed_bytes(scanout.width, scanout.height, scanout.stride);
        if scanout.data.len() < needed {
            return Err(Error::TooSmall {
                width: scanout.width,
                height: scanout.height,
                stride: scanout.stride,
                needed,
                got: scanout.data.len(),
            });
        }
        Ok(Self {
            width: scanout.width,
            height: scanout.height,
            stride: scanout.stride,
            pixels: Pixels::Owned(scanout.data),
        })
    }

    pub fn from_map(scanout: &ScanoutMap) -> Result<Self, Error> {
        check_format(scanout.pixman_format)?;
        let needed = needed_bytes(scanout.width, scanout.height, scanout.stride);
        let mapping = Mapping::new(&scanout.fd, scanout.offset as usize, needed)?;
        Ok(Self {
            width: scanout.width,
            height: scanout.height,
            stride: scanout.stride,
            pixels: Pixels::Mapped(mapping),
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn stride(&self) -> u32 {
        self.stride
    }

    pub fn bytes(&self) -> &[u8] {
        match &self.pixels {
            Pixels::Owned(bytes) => bytes,
            Pixels::Mapped(mapping) => mapping.bytes(),
        }
    }

    /// Clips an area the guest reports, which may be negative or overhang,
    /// to the surface's bounds.
    pub fn clip(&self, x: i32, y: i32, width: i32, height: i32) -> Rect {
        let x = x.max(0).unsigned_abs().min(self.width);
        let y = y.max(0).unsigned_abs().min(self.height);
        Rect {
            x,
            y,
            width: width.max(0).unsigned_abs().min(self.width - x),
            height: height.max(0).unsigned_abs().min(self.height - y),
        }
    }

    /// Copies an inline update into the surface, clipped to its bounds.
    ///
    /// Mapped surfaces share memory with the guest and need no copy, so
    /// updates for them are ignored.
    pub fn apply(&mut self, update: &Update) -> Result<(), Error> {
        check_format(update.pixman_format)?;
        let Rect {
            x,
            y,
            width,
            height,
        } = self.clip(update.x, update.y, update.width, update.height);
        let Pixels::Owned(bytes) = &mut self.pixels else {
            return Ok(());
        };

        let needed = needed_bytes(width, height, update.stride);
        if update.data.len() < needed {
            return Err(Error::TooSmall {
                width,
                height,
                stride: update.stride,
                needed,
                got: update.data.len(),
            });
        }

        let (x, y) = (x as usize, y as usize);
        let row_bytes = width as usize * BYTES_PER_PIXEL;
        let source_stride = update.stride as usize;
        let stride = self.stride as usize;
        (0..height as usize).for_each(|row| {
            let source = &update.data[row * source_stride..][..row_bytes];
            let start = (y + row) * stride + x * BYTES_PER_PIXEL;
            bytes[start..start + row_bytes].copy_from_slice(source);
        });
        Ok(())
    }
}
