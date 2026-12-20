use crate::{
    frame::{Frame, Image, Xrgb},
    surface::Surface,
};

const LETTERBOX: Xrgb = Xrgb(0x0000_0000);

/// What the foreground guest last showed, and whether the display is behind.
#[derive(Default)]
pub struct Screen {
    surface: Option<Surface>,
    dirty: bool,
}

impl Screen {
    pub fn replace(&mut self, surface: Option<Surface>) {
        self.surface = surface;
        self.dirty = true;
    }

    pub fn surface_mut(&mut self) -> Option<&mut Surface> {
        self.surface.as_mut()
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Returns a drawing function when there is something new to show.
    pub fn take_frame(&mut self) -> Option<impl FnOnce(&mut Frame) + '_> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        self.surface
            .as_ref()
            .map(|surface| move |frame: &mut Frame| draw(frame, surface))
    }
}

/// Draws the guest centred, letterboxed when it is smaller than the panel.
fn draw(frame: &mut Frame, surface: &Surface) {
    frame.fill(LETTERBOX);
    let image = Image {
        width: surface.width(),
        height: surface.height(),
        stride: surface.stride(),
        bytes: surface.bytes(),
    };
    let x = frame.width().saturating_sub(image.width) / 2;
    let y = frame.height().saturating_sub(image.height) / 2;
    frame.blit(&image, x, y);
}
