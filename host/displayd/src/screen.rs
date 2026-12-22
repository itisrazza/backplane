use crate::{
    damage::Damage,
    frame::{Frame, Image, Rect, Xrgb},
    icons::Icon,
    menu, splash,
    surface::Surface,
    text::{self, Font},
};

const LETTERBOX: Xrgb = Xrgb(0x0000_0000);

// The menu follows the management UI: a black title bar, a white list, and
// the selected item in navy.
const MENU_BORDER: Xrgb = Xrgb(0x0080_8080);
const MENU_TITLE_BACKGROUND: Xrgb = Xrgb(0x0040_4040);
const MENU_TITLE_TEXT: Xrgb = Xrgb(0x00ff_ffff);
const MENU_SUBTITLE_TEXT: Xrgb = Xrgb(0x00e0_e0e0);
const MENU_BACKGROUND: Xrgb = Xrgb(0x00ff_ffff);
const MENU_TEXT: Xrgb = Xrgb(0x0000_0000);
const MENU_SELECTED_BACKGROUND: Xrgb = Xrgb(0x0000_0080);
const MENU_SELECTED_TEXT: Xrgb = Xrgb(0x00ff_ffff);
const MENU_MIN_WIDTH: u32 = 240;
const MENU_PADDING: u32 = 8;
/// A row holds a line of text or an icon, with this much above and below.
const MENU_ROW_PADDING: u32 = 4;
const ICON_SIZE: u32 = 16;

/// What is on screen: the foreground guest, or the splash until there is one,
/// with the interrupt menu over it when open.
pub struct Screen {
    surface: Option<Surface>,
    menu: Option<menu::View>,
    font: Font,
    damage: Damage,
    /// What the last frame drew. With two buffers, the one drawn next missed it.
    previous: Damage,
}

impl Screen {
    pub fn new() -> Result<Self, text::Error> {
        Ok(Self {
            surface: None,
            menu: None,
            font: Font::new()?,
            damage: Damage::None,
            previous: Damage::Full,
        })
    }

    pub fn replace(&mut self, surface: Option<Surface>) {
        self.surface = surface;
        self.damage = Damage::Full;
    }

    pub fn surface_mut(&mut self) -> Option<&mut Surface> {
        self.surface.as_mut()
    }

    /// Notes that the guest changed this area of its surface. Areas outside the
    /// surface are clipped.
    pub fn damage_guest(&mut self, x: i32, y: i32, width: i32, height: i32) {
        if let Some(surface) = &self.surface {
            self.damage.add(surface.clip(x, y, width, height));
        }
    }

    pub fn set_menu(&mut self, menu: Option<menu::View>) {
        self.menu = menu;
        self.damage = Damage::Full;
    }

    /// Returns a drawing function when there is something new to show.
    pub fn take_frame(&mut self) -> Option<impl FnOnce(&mut Frame) + '_> {
        if self.damage.is_none() {
            return None;
        }
        let region = self.damage.union(&self.previous);
        self.previous = std::mem::take(&mut self.damage);
        Some(move |frame: &mut Frame| {
            match &self.surface {
                Some(surface) => draw_guest(frame, surface, &region),
                None => splash::draw(frame),
            }
            if let Some(menu) = &self.menu {
                draw_menu(frame, &mut self.font, menu);
            }
        })
    }
}

/// Draws the damaged parts of the guest, centred and letterboxed when it is
/// smaller than the panel.
fn draw_guest(frame: &mut Frame, surface: &Surface, region: &Damage) {
    let image = Image {
        width: surface.width(),
        height: surface.height(),
        stride: surface.stride(),
        bytes: surface.bytes(),
    };
    let left = frame.width().saturating_sub(image.width) / 2;
    let top = frame.height().saturating_sub(image.height) / 2;
    match region {
        Damage::None => {}
        Damage::Full => {
            frame.fill(LETTERBOX);
            frame.blit(&image, left, top);
        }
        Damage::Rects(rects) => rects
            .iter()
            .for_each(|&rect| frame.blit(&image.crop(rect), left + rect.x, top + rect.y)),
    }
}

/// Draws the menu as a bordered panel in the middle of the frame.
fn draw_menu(frame: &mut Frame, font: &mut Font, menu: &menu::View) {
    let row_height = font.glyph_height().max(ICON_SIZE) + 2 * MENU_ROW_PADDING;
    let label_offset = MENU_PADDING + ICON_SIZE + MENU_PADDING;

    let widest_item = menu
        .items
        .iter()
        .map(|item| label_offset + font.width_of(&item.label) + 1 + MENU_PADDING)
        .max()
        .unwrap_or(0);
    let subtitle_offset = font.width_of(&menu.title) + 1 + font.glyph_width();
    let title_width = subtitle_offset
        + menu
            .subtitle
            .as_deref()
            .map_or(0, |subtitle| font.width_of(subtitle));
    let width = (title_width + 2 * MENU_PADDING)
        .max(widest_item)
        .max(MENU_MIN_WIDTH);
    let item_count = u32::try_from(menu.items.len()).unwrap_or(u32::MAX);
    let list_height = item_count.saturating_mul(row_height) + 2 * MENU_ROW_PADDING;
    let panel = Rect::centred(
        frame.width(),
        frame.height(),
        width,
        row_height + list_height,
    );

    frame.fill_rect(
        Rect {
            x: panel.x.saturating_sub(1),
            y: panel.y.saturating_sub(1),
            width: panel.width + 2,
            height: panel.height + 2,
        },
        MENU_BORDER,
    );
    frame.fill_rect(
        Rect {
            height: row_height,
            ..panel
        },
        MENU_TITLE_BACKGROUND,
    );
    let text_inset = (row_height - font.glyph_height()) / 2;
    draw_title(
        frame,
        font,
        menu,
        panel.x + MENU_PADDING,
        panel.y + text_inset,
        subtitle_offset,
    );

    let list_top = panel.y + row_height;
    frame.fill_rect(
        Rect {
            y: list_top,
            height: list_height,
            ..panel
        },
        MENU_BACKGROUND,
    );
    let icon_inset = (row_height - ICON_SIZE) / 2;
    (list_top + MENU_ROW_PADDING..)
        .step_by(row_height as usize)
        .zip(menu.items.iter().enumerate())
        .for_each(|(row_y, (index, item))| {
            let colour = if index == menu.selected {
                frame.fill_rect(
                    Rect {
                        y: row_y,
                        height: row_height,
                        ..panel
                    },
                    MENU_SELECTED_BACKGROUND,
                );
                MENU_SELECTED_TEXT
            } else {
                MENU_TEXT
            };
            draw_icon(
                frame,
                item.icon,
                panel.x + MENU_PADDING,
                row_y + icon_inset,
                colour,
            );
            let draw = if index == menu.selected {
                Font::draw_bold
            } else {
                Font::draw
            };
            draw(
                font,
                frame,
                &item.label,
                panel.x + label_offset,
                row_y + text_inset,
                colour,
            );
        });
}

/// The title in bold, and the subtitle after it, `subtitle_offset` along.
fn draw_title(
    frame: &mut Frame,
    font: &mut Font,
    menu: &menu::View,
    x: u32,
    y: u32,
    subtitle_offset: u32,
) {
    font.draw_bold(frame, &menu.title, x, y, MENU_TITLE_TEXT);
    if let Some(subtitle) = &menu.subtitle {
        font.draw(frame, subtitle, x + subtitle_offset, y, MENU_SUBTITLE_TEXT);
    }
}

fn draw_icon(frame: &mut Frame, icon: Icon, x: u32, y: u32, colour: Xrgb) {
    (y..).zip(icon.rows()).for_each(|(row_y, &row)| {
        (0..ICON_SIZE)
            .filter(|column| row & (1 << (ICON_SIZE - 1 - column)) != 0)
            .for_each(|column| frame.put_pixel(x + column, row_y, colour));
    });
}
