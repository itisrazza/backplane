use crate::frame::{Frame, Rect, Xrgb};

const BACKGROUND: Xrgb = Xrgb(0x0000_0000);
const BAR: Xrgb = Xrgb(0x00c0_c0c0);

const BAR_COUNT: u32 = 3;

/// Draws the boot splash: a placeholder mark of three bus lines, centred.
pub fn draw(frame: &mut Frame) {
    frame.fill(BACKGROUND);

    let bar_width = frame.width() / 6;
    let bar_height = (frame.height() / 120).max(2);
    let gap = bar_height * 2;
    let mark_height = BAR_COUNT * bar_height + (BAR_COUNT - 1) * gap;
    let mark = Rect::centred(frame.width(), frame.height(), bar_width, mark_height);

    (0..BAR_COUNT)
        .map(|index| Rect {
            x: mark.x,
            y: mark.y + index * (bar_height + gap),
            width: bar_width,
            height: bar_height,
        })
        .for_each(|bar| frame.fill_rect(bar, BAR));
}
