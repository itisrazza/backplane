use crate::{
    frame::{Frame, Image, Rect, Xrgb},
    menu, splash,
    surface::Surface,
    text::{self, Font},
};

const LETTERBOX: Xrgb = Xrgb(0x0000_0000);

const MENU_BORDER: Xrgb = Xrgb(0x00c0_c0c0);
const MENU_BACKGROUND: Xrgb = Xrgb(0x0020_2020);
const MENU_TEXT: Xrgb = Xrgb(0x00e0_e0e0);
const MENU_SELECTED_BACKGROUND: Xrgb = Xrgb(0x00c0_c0c0);
const MENU_SELECTED_TEXT: Xrgb = Xrgb(0x0000_0000);
const MENU_BORDER_WIDTH: u32 = 2;

/// What is on screen: the foreground guest, or the splash until there is one,
/// with the interrupt menu over it when open.
pub struct Screen {
    surface: Option<Surface>,
    menu: Option<menu::View>,
    font: Font,
    dirty: bool,
}

impl Screen {
    pub fn new() -> Result<Self, text::Error> {
        Ok(Self {
            surface: None,
            menu: None,
            font: Font::new()?,
            dirty: false,
        })
    }

    pub fn replace(&mut self, surface: Option<Surface>) {
        self.surface = surface;
        self.dirty = true;
    }

    pub fn surface_mut(&mut self) -> Option<&mut Surface> {
        self.surface.as_mut()
    }

    pub fn set_menu(&mut self, menu: Option<menu::View>) {
        self.menu = menu;
        self.dirty = true;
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
        Some(move |frame: &mut Frame| {
            match &self.surface {
                Some(surface) => draw_guest(frame, surface),
                None => splash::draw(frame),
            }
            if let Some(menu) = &self.menu {
                draw_menu(frame, &mut self.font, menu);
            }
        })
    }
}

/// Draws the guest centred, letterboxed when it is smaller than the panel.
fn draw_guest(frame: &mut Frame, surface: &Surface) {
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

/// Draws the menu as a bordered panel in the middle of the frame.
fn draw_menu(frame: &mut Frame, font: &mut Font, menu: &menu::View) {
    let glyph_width = font.glyph_width();
    let glyph_height = font.glyph_height();
    let padding = glyph_height / 2;
    let row_height = glyph_height + glyph_height / 4;
    let title_gap = glyph_height / 2;

    let widest_item = menu
        .items
        .iter()
        .map(|item| font.width_of(item) + 2 * glyph_width)
        .max()
        .unwrap_or(0);
    let content_width = font.width_of(menu.title).max(widest_item);
    let item_count = u32::try_from(menu.items.len()).unwrap_or(u32::MAX);
    let panel = Rect::centred(
        frame.width(),
        frame.height(),
        content_width + 2 * padding,
        padding + glyph_height + title_gap + item_count.saturating_mul(row_height) + padding,
    );

    frame.fill_rect(
        Rect {
            x: panel.x.saturating_sub(MENU_BORDER_WIDTH),
            y: panel.y.saturating_sub(MENU_BORDER_WIDTH),
            width: panel.width + 2 * MENU_BORDER_WIDTH,
            height: panel.height + 2 * MENU_BORDER_WIDTH,
        },
        MENU_BORDER,
    );
    frame.fill_rect(panel, MENU_BACKGROUND);

    let left = panel.x + padding;
    font.draw(frame, menu.title, left, panel.y + padding, MENU_TEXT);

    let items_top = panel.y + padding + glyph_height + title_gap;
    (items_top..)
        .step_by(row_height as usize)
        .zip(menu.items.iter().enumerate())
        .for_each(|(row_y, (index, item))| {
            let text = if index == menu.selected {
                frame.fill_rect(
                    Rect {
                        x: left,
                        y: row_y,
                        width: content_width,
                        height: row_height,
                    },
                    MENU_SELECTED_BACKGROUND,
                );
                MENU_SELECTED_TEXT
            } else {
                MENU_TEXT
            };
            let text_y = row_y + (row_height - glyph_height) / 2;
            font.draw(frame, item, left + glyph_width, text_y, text);
        });
}
