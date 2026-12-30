//! A picture file for another model to look at (T307 CW-04). A page of a PDF counts:
//! `report.pdf#2`.

use super::places::Places;
use crate::screen_control::{encode, fit};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

const BIGGEST: u64 = 40 * 1024 * 1024;
const MOST_PIXELS: u64 = 80_000_000;

pub struct Seen {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

pub fn look(places: &Places, scratch: &Path, asked: &str) -> Result<Seen, &'static str> {
    let (name, page) = match asked.rsplit_once('#') {
        Some((name, page)) if page.parse::<u32>().is_ok() => (name, page),
        _ => (asked, "1"),
    };
    // Its own `/tmp` is under the system's, and holds no secrets.
    let path = places.to_read(name)?;
    let is_pdf = path
        .extension()
        .is_some_and(|end| end.eq_ignore_ascii_case("pdf"));
    if !is_pdf {
        return read(&path);
    }
    let made = scratch.join("page-to-look-at");
    let is_made = Command::new("pdftoppm")
        .args(["-jpeg", "-r", "110", "-singlefile", "-f", page, "-l", page])
        .arg(&path)
        .arg(&made)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "pdftoppm_is_not_installed")?
        .success();
    let made = made.with_extension("jpg");
    if !is_made || !made.exists() {
        return Err("no_such_page");
    }
    let seen = read(&made);
    let _ = fs::remove_file(made);
    seen
}

fn read(path: &Path) -> Result<Seen, &'static str> {
    const NOT_A_PICTURE: &str = "not_a_picture_use_png_jpeg_webp_or_a_pdf_page";
    if fs::metadata(path).map_err(|_| "not_found")?.len() > BIGGEST {
        return Err("too_big_to_look_at");
    }
    let open = || {
        image::ImageReader::open(path)
            .and_then(image::ImageReader::with_guessed_format)
            .map_err(|_| "not_found")
    };
    let (width, height) = open()?.into_dimensions().map_err(|_| NOT_A_PICTURE)?;
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return Err("too_big_to_look_at");
    }
    let picture = open()?.decode().map_err(|_| NOT_A_PICTURE)?;
    // What is clear is white, as on paper.
    let mut paper = image::RgbaImage::from_pixel(width, height, image::Rgba([255; 4]));
    image::imageops::overlay(&mut paper, &picture.to_rgba8(), 0, 0);
    let picture = image::DynamicImage::ImageRgba8(paper).to_rgb8();
    let (width, height) = fit(width, height);
    let bytes = encode(picture, (width, height))?;
    Ok(Seen {
        width,
        height,
        bytes,
    })
}
