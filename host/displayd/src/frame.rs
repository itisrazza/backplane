#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub fn centred(outer_width: u32, outer_height: u32, width: u32, height: u32) -> Self {
        Self {
            x: outer_width.saturating_sub(width) / 2,
            y: outer_height.saturating_sub(height) / 2,
            width,
            height,
        }
    }
}

/// A pixel in XRGB8888, stored as `0x00RRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Xrgb(pub u32);

const BYTES_PER_PIXEL: usize = 4;

/// A borrowed XRGB8888 image, `stride` bytes per row.
pub struct Image<'a> {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub bytes: &'a [u8],
}

impl<'a> Image<'a> {
    /// The part of the image inside `rect`, clipped to its bounds.
    pub fn crop(&self, rect: Rect) -> Image<'a> {
        let x = rect.x.min(self.width);
        let y = rect.y.min(self.height);
        let start = y as usize * self.stride as usize + x as usize * BYTES_PER_PIXEL;
        Image {
            width: rect.width.min(self.width - x),
            height: rect.height.min(self.height - y),
            stride: self.stride,
            bytes: self.bytes.get(start..).unwrap_or_default(),
        }
    }
}

/// A mapped XRGB8888 buffer that can be drawn into.
pub struct Frame<'a> {
    width: u32,
    height: u32,
    pitch: usize,
    bytes: &'a mut [u8],
}

impl<'a> Frame<'a> {
    pub fn new(width: u32, height: u32, pitch: u32, bytes: &'a mut [u8]) -> Self {
        Self {
            width,
            height,
            pitch: pitch as usize,
            bytes,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn fill(&mut self, colour: Xrgb) {
        self.fill_rect(
            Rect {
                x: 0,
                y: 0,
                width: self.width,
                height: self.height,
            },
            colour,
        );
    }

    /// Copies an XRGB8888 image to (`x`, `y`), clipped to the frame's bounds.
    pub fn blit(&mut self, image: &Image, x: u32, y: u32) {
        let left = x.min(self.width) as usize;
        let top = y.min(self.height) as usize;
        let width = (image.width as usize).min(self.width as usize - left);
        let height = (image.height as usize).min(self.height as usize - top);
        let row_bytes = width * BYTES_PER_PIXEL;
        let image_stride = image.stride as usize;

        for row in 0..height {
            let source = &image.bytes[row * image_stride..][..row_bytes];
            let start = (top + row) * self.pitch + left * BYTES_PER_PIXEL;
            self.bytes[start..start + row_bytes].copy_from_slice(source);
        }
    }

    /// Sets one pixel, ignoring positions outside the frame.
    pub fn put_pixel(&mut self, x: u32, y: u32, colour: Xrgb) {
        if x >= self.width || y >= self.height {
            return;
        }
        let start = y as usize * self.pitch + x as usize * BYTES_PER_PIXEL;
        self.bytes[start..start + BYTES_PER_PIXEL].copy_from_slice(&colour.0.to_le_bytes());
    }

    /// Fills `rect`, clipped to the frame's bounds.
    pub fn fill_rect(&mut self, rect: Rect, colour: Xrgb) {
        let left = rect.x.min(self.width) as usize;
        let right = rect.x.saturating_add(rect.width).min(self.width) as usize;
        let top = rect.y.min(self.height) as usize;
        let bottom = rect.y.saturating_add(rect.height).min(self.height) as usize;
        let pixel = colour.0.to_le_bytes();

        for row in top..bottom {
            let start = row * self.pitch + left * BYTES_PER_PIXEL;
            let end = row * self.pitch + right * BYTES_PER_PIXEL;
            self.bytes[start..end]
                .as_chunks_mut::<BYTES_PER_PIXEL>()
                .0
                .iter_mut()
                .for_each(|bytes| bytes.copy_from_slice(&pixel));
        }
    }
}
