//! App icon matching the theme. The layout is the base icon, only the color of "RIP" follows the
//! theme; the developer build gets a yellow DEV badge. On Mac this becomes the Dock icon too (while
//! the app is not running, Finder shows the base icon).

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{LazyLock, Mutex};

use image::{Rgba, RgbaImage};

const BASE: &[u8] = include_bytes!("../icons/app-base.png");

/// (background, VID, RIP); the Default (VD) theme is the original icon.
fn colors(style: &str) -> Option<([u8; 3], [u8; 3], [u8; 3])> {
    let bg = [0x1d, 0x1d, 0x1f];
    let white = [0xff, 0xff, 0xff];
    match style {
        "PH" => Some((bg, white, [0xff, 0x90, 0x01])),
        "YT" => Some((bg, white, [0xff, 0x33, 0x47])),
        "TV" => Some((bg, white, [0xa3, 0x70, 0xff])),
        _ => None,
    }
}

fn recolor(src: &RgbaImage, (bg, vid_c, rip_c): ([u8; 3], [u8; 3], [u8; 3])) -> RgbaImage {
    let dark = 0x1d as f32; // brightness of the base icon background
    let scale = 255.0 / (255.0 - dark);
    let mut out = RgbaImage::new(src.width(), src.height());
    for (x, y, p) in src.enumerate_pixels() {
        let [r, g, b, a] = p.0;
        let (r, g, b) = (r as f32, g as f32, b as f32);
        // the orange RIP: where red is much stronger than blue
        let rip = ((r - b).max(0.0) * scale).min(255.0) / 255.0;
        // the white VID: the darkest channel, without the RIP
        let low = r.min(g).min(b);
        let vid = ((low - dark) * scale).clamp(0.0, 255.0) / 255.0 * (1.0 - rip);
        let mix = |c: usize| {
            let base = bg[c] as f32;
            let v = base * (1.0 - vid) + vid_c[c] as f32 * vid;
            (v * (1.0 - rip) + rip_c[c] as f32 * rip).round() as u8
        };
        out.put_pixel(x, y, Rgba([mix(0), mix(1), mix(2), a]));
    }
    out
}

/// Yellow DEV badge in the bottom right corner of the developer build icon.
fn dev_badge(img: &mut RgbaImage) {
    let k = img.width() as f32 / 1024.0;
    let (x0, y0, x1, y1, r) = (560.0 * k, 800.0 * k, 1000.0 * k, 990.0 * k, 60.0 * k);
    let yellow = Rgba([0xff, 0xd6, 0x0a, 0xff]);
    for y in y0 as u32..y1 as u32 {
        for x in x0 as u32..x1 as u32 {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // rounded corners
            let cx = fx.clamp(x0 + r, x1 - r);
            let cy = fy.clamp(y0 + r, y1 - r);
            if (fx - cx).powi(2) + (fy - cy).powi(2) <= r * r {
                img.put_pixel(x, y, yellow);
            }
        }
    }
    let fonts = [
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "C:/Windows/Fonts/arialbd.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    ];
    let font = fonts.iter().find_map(|p| ab_glyph::FontVec::try_from_vec_and_index(std::fs::read(p).ok()?, 0).ok());
    if let Some(font) = font {
        let scale = ab_glyph::PxScale::from(130.0 * k);
        let (tw, th) = imageproc::drawing::text_size(scale, &font, "DEV");
        let x = ((x0 + x1) / 2.0 - tw as f32 / 2.0) as i32;
        let y = ((y0 + y1) / 2.0 - th as f32 / 2.0) as i32;
        imageproc::drawing::draw_text_mut(img, Rgba([0, 0, 0, 0xff]), x, y, scale, &font, "DEV");
    }
}

/// The icon for a theme (RGBA), built once per theme.
pub fn theme_icon(style: &str) -> RgbaImage {
    static CACHE: LazyLock<Mutex<HashMap<String, RgbaImage>>> = LazyLock::new(Mutex::default);
    if let Some(img) = CACHE.lock().unwrap().get(style) {
        return img.clone();
    }
    let base = image::load_from_memory(BASE).map(|i| i.to_rgba8()).unwrap_or_else(|_| RgbaImage::new(1, 1));
    let mut img = match colors(style) {
        Some(c) => recolor(&base, c),
        None => base,
    };
    if crate::IS_DEV {
        dev_badge(&mut img);
    }
    CACHE.lock().unwrap().insert(style.into(), img.clone());
    img
}

pub fn png_bytes(img: &RgbaImage, size: u32) -> Vec<u8> {
    let small = image::imageops::resize(img, size, size, image::imageops::FilterType::Lanczos3);
    let mut out = Cursor::new(Vec::new());
    let _ = small.write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}

/// The icon as PNG in a data: URL (so the UI gets it as an image).
pub fn png_data_url(img: &RgbaImage, size: u32) -> String {
    format!("data:image/png;base64,{}", base64(&png_bytes(img, size)))
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Replace the Dock icon (Mac; must be called on the main thread).
#[cfg(target_os = "macos")]
pub fn set_dock_icon(png: &[u8]) {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;
    let Some(mtm) = MainThreadMarker::new() else { return };
    let data = NSData::with_bytes(png);
    let Some(img) = NSImage::initWithData(NSImage::alloc(), &data) else { return };
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: we are on the main thread (MainThreadMarker) and pass a valid image
    unsafe { app.setApplicationIconImage(Some(&img)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_kodolas() {
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn ikon_szinek() {
        let base = image::load_from_memory(BASE).unwrap().to_rgba8();
        let ph = theme_icon("PH");
        assert_eq!(ph.dimensions(), base.dimensions());
        if let Ok(dir) = std::env::var("VR_ICON_OUT") {
            for s in ["VD", "PH", "YT", "TV"] {
                std::fs::write(format!("{dir}/ikon_{s}.png"), png_bytes(&theme_icon(s), 256)).unwrap();
            }
        }
    }
}
