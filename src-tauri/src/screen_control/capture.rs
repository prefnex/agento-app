//! Pictures of the screen. They live in memory only, never on disk or in a log (SCN-30).

use super::view::Screen;
use image::{
    codecs::jpeg::JpegEncoder,
    imageops::{self, FilterType},
    RgbImage,
};

/// The server takes 900,000 characters of Base64, a third more than the bytes.
const MOST_BYTES: usize = 640_000;

type Result<T> = std::result::Result<T, &'static str>;
const FAILED: &str = "capture_failed";

/// A JPEG of the picture at this size, with less quality when it is too big to send.
pub fn encode(picture: RgbImage, (width, height): (u32, u32)) -> Result<Vec<u8>> {
    let sized = if picture.dimensions() == (width, height) {
        picture
    } else {
        imageops::resize(&picture, width, height, FilterType::Triangle)
    };
    for quality in [80, 60, 35] {
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, quality)
            .encode_image(&sized)
            .map_err(|_| FAILED)?;
        if bytes.len() <= MOST_BYTES {
            return Ok(bytes);
        }
    }
    Err("picture_too_big")
}

fn number(mut screens: Vec<(bool, Screen)>) -> Vec<Screen> {
    screens.sort_by_key(|(is_main, screen)| (!is_main, screen.x, screen.y));
    screens
        .into_iter()
        .zip(1..)
        .map(|((_, screen), number)| Screen { number, ..screen })
        .collect()
}

/// X11, asked directly: `xcap` on Linux needs the libraries of PipeWire even here.
#[cfg(target_os = "linux")]
mod system {
    use super::{number, Result, Screen, FAILED};
    use image::RgbImage;
    use x11rb::{
        connection::Connection,
        protocol::{
            randr::ConnectionExt as _,
            xproto::{ConnectionExt as _, ImageFormat, ImageOrder},
        },
        rust_connection::RustConnection,
    };

    fn connect() -> Result<(RustConnection, u32)> {
        let (connection, screen) = x11rb::connect(None).map_err(|_| FAILED)?;
        let root = connection.setup().roots[screen].root;
        Ok((connection, root))
    }

    pub fn screens() -> Result<Vec<Screen>> {
        let (connection, root) = connect()?;
        let monitors = connection
            .randr_get_monitors(root, true)
            .map_err(|_| FAILED)?
            .reply()
            .map_err(|_| FAILED)?
            .monitors;
        Ok(number(
            monitors
                .into_iter()
                .map(|monitor| {
                    let screen = Screen {
                        number: 0,
                        x: monitor.x.into(),
                        y: monitor.y.into(),
                        width: monitor.width.into(),
                        height: monitor.height.into(),
                    };
                    (monitor.primary, screen)
                })
                .collect(),
        ))
    }

    pub fn capture(screen: &Screen) -> Result<RgbImage> {
        let (connection, root) = connect()?;
        let side = |length: u32| u16::try_from(length).map_err(|_| FAILED);
        let start = |at: i32| i16::try_from(at).map_err(|_| FAILED);
        let picture = connection
            .get_image(
                ImageFormat::Z_PIXMAP,
                root,
                start(screen.x)?,
                start(screen.y)?,
                side(screen.width)?,
                side(screen.height)?,
                u32::MAX,
            )
            .map_err(|_| FAILED)?
            .reply()
            .map_err(|_| FAILED)?;
        // Every desktop of today: 32 bits a pixel, blue first.
        let setup = connection.setup();
        if !matches!(picture.depth, 24 | 32)
            || setup.image_byte_order != ImageOrder::LSB_FIRST
            || picture.data.len() != screen.width as usize * screen.height as usize * 4
        {
            return Err("unsupported_display");
        }
        let colors = picture
            .data
            .chunks_exact(4)
            .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
            .collect();
        RgbImage::from_raw(screen.width, screen.height, colors).ok_or(FAILED)
    }
}

#[cfg(not(target_os = "linux"))]
mod system {
    use super::{number, Result, Screen, FAILED};
    use image::{DynamicImage, RgbImage};
    use xcap::Monitor;

    fn monitors() -> Result<Vec<(bool, Screen, Monitor)>> {
        Monitor::all()
            .map_err(|_| FAILED)?
            .into_iter()
            .map(|monitor| {
                let screen = Screen {
                    number: 0,
                    x: monitor.x().map_err(|_| FAILED)?,
                    y: monitor.y().map_err(|_| FAILED)?,
                    width: monitor.width().map_err(|_| FAILED)?,
                    height: monitor.height().map_err(|_| FAILED)?,
                };
                Ok((monitor.is_primary().unwrap_or(false), screen, monitor))
            })
            .collect()
    }

    pub fn screens() -> Result<Vec<Screen>> {
        let found = monitors()?;
        Ok(number(
            found
                .into_iter()
                .map(|(is_main, screen, _)| (is_main, screen))
                .collect(),
        ))
    }

    pub fn capture(screen: &Screen) -> Result<RgbImage> {
        let found = monitors()?;
        let (_, _, monitor) = found
            .into_iter()
            .find(|(_, each, _)| (each.x, each.y) == (screen.x, screen.y))
            .ok_or(FAILED)?;
        let picture = monitor.capture_image().map_err(|_| FAILED)?;
        Ok(DynamicImage::ImageRgba8(picture).into_rgb8())
    }
}

pub use system::{capture, screens};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_is_hard_to_compress_still_fits() {
        let mut seed = 7_u32;
        let noise = RgbImage::from_fn(2560, 1440, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [_, r, g, b] = seed.to_be_bytes();
            image::Rgb([r, g, b])
        });
        let bytes = encode(noise, (1280, 720)).unwrap();
        assert!(bytes.len() <= MOST_BYTES);
        assert_eq!(&bytes[..3], [0xFF, 0xD8, 0xFF]);
    }

    #[test]
    fn the_main_screen_is_number_one() {
        let at = |x| Screen {
            number: 0,
            x,
            y: 0,
            width: 10,
            height: 10,
        };
        let numbered = number(vec![(false, at(-10)), (true, at(0)), (false, at(10))]);
        let order: Vec<_> = numbered.iter().map(|each| (each.number, each.x)).collect();
        assert_eq!(order, [(1, 0), (2, -10), (3, 10)]);
    }
}
