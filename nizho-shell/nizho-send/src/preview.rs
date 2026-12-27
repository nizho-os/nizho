//! The preview: the middle square of a picture, turned the right way up, scaled and encoded again,
//! so that nothing else from the file (place, camera, time) goes with it.

use gtk4::gdk_pixbuf::{Colorspace, InterpType, Pixbuf};
use std::fs::File;
use std::os::fd::AsRawFd;

/// Twice the drawn 296, for a screen at 200%.
const SIDE: i32 = 592;
const MAX_BYTES: usize = 512 * 1024;
/// Larger pictures get the type icon.
const MAX_PIXELS: i64 = 64_000_000;
const MAX_FILE: u64 = 64 * 1024 * 1024;

pub fn make(file: &File, mime: &str) -> Option<Vec<u8>> {
    if !matches!(mime, "image/jpeg" | "image/png" | "image/webp" | "image/gif" | "image/bmp" | "image/tiff")
        || file.metadata().ok()?.len() > MAX_FILE
    {
        return None;
    }
    // The file that is already open, so this cannot read another one.
    let path = format!("/proc/self/fd/{}", file.as_raw_fd());
    let Some((_, width, height)) = Pixbuf::file_info(&path) else {
        eprintln!("nizho-send: preview: no size");
        return None;
    };
    if i64::from(width) * i64::from(height) > MAX_PIXELS {
        return None;
    }
    let picture = Pixbuf::from_file(&path).map_err(|e| eprintln!("nizho-send: preview: {e}")).ok()?;
    let picture = picture.apply_embedded_orientation().unwrap_or(picture);
    let edge = picture.width().min(picture.height());
    let square = picture.new_subpixbuf((picture.width() - edge) / 2, (picture.height() - edge) / 2, edge, edge);
    for side in [SIDE.min(edge), 296.min(edge)] {
        // On white, so a see-through picture does not turn black as a JPEG.
        let flat = Pixbuf::new(Colorspace::Rgb, false, 8, side, side)?;
        flat.fill(0xffffffff);
        let scale = f64::from(side) / f64::from(edge);
        square.composite(&flat, 0, 0, side, side, 0.0, 0.0, scale, scale, InterpType::Bilinear, 255);
        for quality in ["88", "70"] {
            let bytes = flat.save_to_bufferv("jpeg", &[("quality", quality)]).ok()?;
            if bytes.len() <= MAX_BYTES {
                return Some(bytes);
            }
        }
    }
    None
}
