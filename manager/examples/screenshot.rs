//! Renders the UI with sample data to a PNG, with no display needed:
//!
//! ```sh
//! cargo run -p backplane-manager --example screenshot -- out.png [width height [page]]
//! ```

use std::{env, error::Error, fs::File, io::BufWriter, rc::Rc};

use backplane_manager::Manager;
use slint::{
    ComponentHandle, PhysicalSize, PlatformError, Rgb8Pixel,
    platform::{
        Platform, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

struct Headless {
    window: Rc<MinimalSoftwareWindow>,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let output = args
        .first()
        .ok_or("usage: screenshot OUTPUT.png [WIDTH HEIGHT [PAGE]]")?;
    let number = |index: usize, default: u32| {
        args.get(index)
            .map_or(Ok(default), |value| value.parse::<u32>())
    };
    let (width, height, page) = (number(1, 800)?, number(2, 600)?, number(3, 0)?);

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless {
        window: window.clone(),
    }))?;

    let manager = Manager::new()?;
    backplane_manager::show_sample(&manager);
    manager.set_current_page(i32::try_from(page)?);
    window.set_size(PhysicalSize::new(width, height));
    manager.show()?;

    let mut pixels = vec![Rgb8Pixel::default(); usize::try_from(width * height)?];
    slint::platform::update_timers_and_animations();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, usize::try_from(width).unwrap_or_default());
    });

    let mut encoder = png::Encoder::new(BufWriter::new(File::create(output)?), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = pixels
        .iter()
        .flat_map(|pixel| [pixel.r, pixel.g, pixel.b])
        .collect();
    encoder.write_header()?.write_image_data(&bytes)?;
    Ok(())
}
