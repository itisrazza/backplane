use spleen_font::PSF2Font;

use crate::frame::{Frame, Xrgb};

#[derive(Debug, thiserror::Error)]
#[error("failed to load the built-in font: {reason}")]
pub struct Error {
    reason: &'static str,
}

/// The Toshiba text-mode font from the Oldschool PC Font Pack, converted by
/// `scripts/gen-psf.py`. The management UI uses the same font.
const TOSHIBA_8X16: &[u8] = include_bytes!("../fonts/ToshibaTxL1-8x16.psfu");

/// A fixed-width bitmap font.
pub struct Font {
    psf: PSF2Font<'static>,
}

impl Font {
    pub fn new() -> Result<Self, Error> {
        PSF2Font::new(TOSHIBA_8X16)
            .map(|psf| Self { psf })
            .map_err(|reason| Error { reason })
    }

    pub fn glyph_width(&self) -> u32 {
        self.psf.width
    }

    pub fn glyph_height(&self) -> u32 {
        self.psf.height
    }

    /// Width of `text` in pixels.
    pub fn width_of(&self, text: &str) -> u32 {
        u32::try_from(text.chars().count())
            .map_or(u32::MAX, |count| count.saturating_mul(self.glyph_width()))
    }

    /// Draws `text` with its top-left corner at (`x`, `y`). Characters the font
    /// lacks are left blank.
    pub fn draw(&mut self, frame: &mut Frame, text: &str, x: u32, y: u32, colour: Xrgb) {
        let glyph_width = self.glyph_width();
        let mut buffer = [0; 4];
        let mut left = x;
        for character in text.chars() {
            let bytes = character.encode_utf8(&mut buffer).as_bytes();
            if let Some(glyph) = self.psf.glyph_for_utf8(bytes) {
                (y..).zip(glyph).for_each(|(row_y, row)| {
                    (left..)
                        .zip(row)
                        .filter(|&(_, on)| on)
                        .for_each(|(column_x, _)| frame.put_pixel(column_x, row_y, colour));
                });
            }
            left = left.saturating_add(glyph_width);
        }
    }

    /// Draws `text` in bold, by drawing it twice, a pixel apart. It is a
    /// pixel wider than [`Self::width_of`] says.
    pub fn draw_bold(&mut self, frame: &mut Frame, text: &str, x: u32, y: u32, colour: Xrgb) {
        self.draw(frame, text, x, y, colour);
        self.draw(frame, text, x + 1, y, colour);
    }
}
