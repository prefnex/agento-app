//! Pictures of the screen. They live in memory only, never on disk or in a log (SCN-30).

use super::view::Screen;
use image::{
    codecs::jpeg::JpegEncoder,
    imageops::{self, FilterType},
    RgbImage,
};

/// Some providers of models count a picture by its bytes. From about 100 KB on, a model
/// then pointed hundreds of pixels beside its target, and took three times as long.
const GOOD_BYTES: usize = 58_000;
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
    let mut bytes = Vec::new();
    for quality in [75, 45, 25] {
        bytes.clear();
        JpegEncoder::new_with_quality(&mut bytes, quality)
            .encode_image(&sized)
            .map_err(|_| FAILED)?;
        if bytes.len() <= GOOD_BYTES {
            return Ok(bytes);
        }
    }
    if bytes.len() <= MOST_BYTES {
        Ok(bytes)
    } else {
        Err("picture_too_big")
    }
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
            composite::ConnectionExt as _,
            randr::ConnectionExt as _,
            xproto::{
                AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, ImageFormat,
                ImageOrder, MapState, WindowClass,
            },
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

    /// Left, top, width and height on the desktop.
    type Place = (i32, i32, i32, i32);

    fn shared(a: Place, b: Place) -> Option<Place> {
        let (left, top) = (a.0.max(b.0), a.1.max(b.1));
        let width = (a.0 + a.2).min(b.0 + b.2) - left;
        let height = (a.1 + a.3).min(b.1 + b.3) - top;
        (width > 0 && height > 0).then_some((left, top, width, height))
    }

    fn place(connection: &RustConnection, window: u32) -> Option<Place> {
        let at = connection.get_geometry(window).ok()?.reply().ok()?;
        let border = 2 * i32::from(at.border_width);
        Some((
            at.x.into(),
            at.y.into(),
            i32::from(at.width) + border,
            i32::from(at.height) + border,
        ))
    }

    /// The window manager's frame around a window, or the window itself.
    fn frame(connection: &RustConnection, root: u32, mut window: u32) -> Option<u32> {
        loop {
            let parent = connection.query_tree(window).ok()?.reply().ok()?.parent;
            if parent == root {
                return Some(window);
            }
            if parent == 0 {
                return None;
            }
            window = parent;
        }
    }

    /// The screen as it would be without these windows, which stay on it: a desktop that
    /// composites keeps what every window shows, also where another one covers it. An error
    /// when this one doesn't.
    pub fn capture_without(screen: &Screen, windows: &[u32]) -> Result<RgbImage> {
        let (connection, root) = connect()?;
        let frames: Vec<u32> = windows
            .iter()
            .filter_map(|window| frame(&connection, root, *window))
            .collect();
        let whole = (
            screen.x,
            screen.y,
            screen.width as i32,
            screen.height as i32,
        );
        let holes: Vec<Place> = frames
            .iter()
            .filter_map(|frame| shared(place(&connection, *frame)?, whole))
            .collect();
        let mut picture = capture(screen)?;
        if holes.is_empty() {
            return Ok(picture);
        }
        let ask = |_| FAILED;
        let compositor = connection
            .intern_atom(false, b"_NET_WM_CM_S0")
            .map_err(ask)?
            .reply()
            .map_err(|_| FAILED)?
            .atom;
        let owner = connection
            .get_selection_owner(compositor)
            .map_err(ask)?
            .reply()
            .map_err(|_| FAILED)?
            .owner;
        if owner == 0 {
            return Err(FAILED);
        }
        connection
            .composite_query_version(0, 4)
            .map_err(ask)?
            .reply()
            .map_err(|_| FAILED)?;
        // Where the desktop draws the result, with the windows still in it.
        let overlay = connection
            .composite_get_overlay_window(root)
            .map_err(ask)?
            .reply()
            .map_err(|_| FAILED)?
            .overlay_win;
        let _ = connection.composite_release_overlay_window(root);
        // From the lowest to the highest.
        let below: Vec<(u32, Place)> = connection
            .query_tree(root)
            .map_err(ask)?
            .reply()
            .map_err(|_| FAILED)?
            .children
            .into_iter()
            .filter(|window| !frames.contains(window) && *window != overlay)
            .filter(|window| {
                connection
                    .get_window_attributes(*window)
                    .ok()
                    .and_then(|asked| asked.reply().ok())
                    .is_some_and(|its| {
                        its.map_state == MapState::VIEWABLE
                            && its.class == WindowClass::INPUT_OUTPUT
                    })
            })
            .filter_map(|window| Some((window, place(&connection, window)?)))
            .collect();
        for hole in holes {
            fill(&connection, &mut picture, screen, hole, &below)?;
        }
        Ok(picture)
    }

    fn fill(
        connection: &RustConnection,
        picture: &mut RgbImage,
        screen: &Screen,
        hole: Place,
        below: &[(u32, Place)],
    ) -> Result<()> {
        // What no window covers is black.
        for y in hole.1..hole.1 + hole.3 {
            for x in hole.0..hole.0 + hole.2 {
                picture
                    .get_pixel_mut((x - screen.x) as u32, (y - screen.y) as u32)
                    .0 = [0; 3];
            }
        }
        for (window, at) in below {
            let Some(part) = shared(*at, hole) else {
                continue;
            };
            // A window that fills the screen may be drawn without the compositor.
            let (depth, data) = pixels(connection, *window, *at, part).ok_or(FAILED)?;
            for (index, pixel) in data.chunks_exact(4).enumerate() {
                let (x, y) = (
                    part.0 + index as i32 % part.2,
                    part.1 + index as i32 / part.2,
                );
                // Colors are multiplied by the alpha already.
                let alpha = if depth == 32 {
                    u16::from(pixel[3])
                } else {
                    255
                };
                let under = picture.get_pixel_mut((x - screen.x) as u32, (y - screen.y) as u32);
                for (color, new) in under.0.iter_mut().zip([pixel[2], pixel[1], pixel[0]]) {
                    let left = u16::from(*color) * (255 - alpha) / 255;
                    *color = (u16::from(new) + left).min(255) as u8;
                }
            }
        }
        Ok(())
    }

    fn pixels(
        connection: &RustConnection,
        window: u32,
        at: Place,
        part: Place,
    ) -> Option<(u8, Vec<u8>)> {
        let pixmap = connection.generate_id().ok()?;
        connection
            .composite_name_window_pixmap(window, pixmap)
            .ok()?
            .check()
            .ok()?;
        let image = connection
            .get_image(
                ImageFormat::Z_PIXMAP,
                pixmap,
                (part.0 - at.0) as i16,
                (part.1 - at.1) as i16,
                part.2 as u16,
                part.3 as u16,
                u32::MAX,
            )
            .ok()
            .and_then(|asked| asked.reply().ok());
        let _ = connection.free_pixmap(pixmap);
        let image = image?;
        let is_known = matches!(image.depth, 24 | 32)
            && image.data.len() == part.2 as usize * part.3 as usize * 4;
        is_known.then_some((image.depth, image.data))
    }

    /// The title and the program of the window in front.
    pub fn front_window() -> Option<String> {
        let (connection, root) = connect().ok()?;
        let atom = |name: &[u8]| {
            let asked = connection.intern_atom(false, name).ok()?;
            Some(asked.reply().ok()?.atom)
        };
        let read = |window: u32, name: u32| {
            let asked = connection
                .get_property(false, window, name, AtomEnum::ANY, 0, 256)
                .ok()?;
            asked.reply().ok()
        };
        let window = read(root, atom(b"_NET_ACTIVE_WINDOW")?)?
            .value32()?
            .next()?;
        if window == 0 {
            return None;
        }
        let title = read(window, atom(b"_NET_WM_NAME")?)
            .map(|name| String::from_utf8_lossy(&name.value).into_owned())
            .unwrap_or_default();
        let class = read(window, AtomEnum::WM_CLASS.into())
            .map(|class| {
                String::from_utf8_lossy(&class.value)
                    .trim_end_matches('\0')
                    .rsplit('\0')
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
            .unwrap_or_default();
        Some(format!("{title} ({class})"))
    }

    /// The windows of a program with one of these names, as its dock counts them, with
    /// their titles. The last used one comes first.
    pub fn windows_of(names: &[String]) -> Option<Vec<(u32, String)>> {
        let (connection, root) = connect().ok()?;
        let atom = |name: &[u8]| {
            let asked = connection.intern_atom(false, name).ok()?;
            Some(asked.reply().ok()?.atom)
        };
        let read = |window: u32, name: u32| {
            let asked = connection
                .get_property(false, window, name, AtomEnum::ANY, 0, 1024)
                .ok()?;
            asked.reply().ok()
        };
        let (title, state) = (atom(b"_NET_WM_NAME")?, atom(b"_NET_WM_STATE")?);
        let not_counted = atom(b"_NET_WM_STATE_SKIP_TASKBAR")?;
        let is_its_own = |window: &u32| {
            read(*window, AtomEnum::WM_CLASS.into()).is_some_and(|class| {
                String::from_utf8_lossy(&class.value)
                    .split('\0')
                    .filter(|part| !part.is_empty())
                    .any(|part| names.iter().any(|name| name.eq_ignore_ascii_case(part)))
            })
        };
        // A dialog comes to the front with the window it belongs to.
        let is_counted = |window: &u32| {
            let is_dialog = read(*window, AtomEnum::WM_TRANSIENT_FOR.into())
                .and_then(|owner| owner.value32()?.next())
                .is_some_and(|owner| owner != 0 && owner != root);
            let is_hidden = read(*window, state)
                .and_then(|states| Some(states.value32()?.any(|each| each == not_counted)))
                .unwrap_or(false);
            !is_dialog && !is_hidden
        };
        // The one on top comes last.
        let windows: Vec<u32> = read(root, atom(b"_NET_CLIENT_LIST_STACKING")?)?
            .value32()?
            .filter(is_its_own)
            .filter(is_counted)
            .collect();
        let named = windows.into_iter().rev().map(|window| {
            let name = read(window, title)
                .map(|name| super::readable(&String::from_utf8_lossy(&name.value)))
                .unwrap_or_default();
            (window, name)
        });
        Some(named.collect())
    }

    pub fn bring_to_front(window: u32) -> Option<()> {
        let (connection, root) = connect().ok()?;
        let asked = connection.intern_atom(false, b"_NET_ACTIVE_WINDOW").ok()?;
        // 2: asked for by a tool the user works with, so it is not held back.
        let message = ClientMessageEvent::new(
            32,
            window,
            asked.reply().ok()?.atom,
            [2, x11rb::CURRENT_TIME, 0, 0, 0],
        );
        connection
            .send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                message,
            )
            .ok()?;
        connection.flush().ok()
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

    #[cfg(target_os = "windows")]
    pub fn front_window() -> Option<String> {
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
        let mut title = [0_u16; 200];
        let length = unsafe { GetWindowTextW(GetForegroundWindow(), &mut title) };
        let title = title.get(..usize::try_from(length).ok()?)?;
        Some(String::from_utf16_lossy(title))
    }

    #[cfg(target_os = "macos")]
    pub fn front_window() -> Option<String> {
        None
    }
}

#[cfg(target_os = "linux")]
pub use system::{bring_to_front, capture_without, windows_of};
pub use system::{capture, screens};

const LONGEST_NAME: usize = 200;

/// What the system calls the window in front: a model takes one program for another in a
/// picture, and not in a name. It goes where the picture goes, and is kept nowhere.
pub fn front_window() -> Option<String> {
    let name = readable(&system::front_window()?);
    (!name.trim().is_empty()).then_some(name)
}

fn readable(name: &str) -> String {
    name.chars()
        .filter(|character| !character.is_control())
        .take(LONGEST_NAME)
        .collect()
}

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

#[cfg(all(test, target_os = "linux"))]
mod window_tests {
    /// Needs a desktop, with windows of these two classes open: see K116.
    #[test]
    #[ignore = "needs a desktop and moves its windows"]
    fn a_program_comes_back_to_the_front_by_its_name() {
        let name = std::env::var("AGENTO_TEST_WINDOW").unwrap();
        assert_eq!(super::windows_of(&["no-such-program".into()]), Some(vec![]));
        let windows = super::windows_of(&[name.to_uppercase()]).unwrap();
        assert_eq!(super::bring_to_front(windows[0].0), Some(()));
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(super::front_window()
            .unwrap()
            .ends_with(&format!("({name})")));
    }
}
