//! Saving screenshots: crop a region out of RGBA pixels and write a PNG.
use std::path::Path;

/// Copies the rectangle (x, y, w, h) out of an RGBA image of size (width, height). The rectangle is clamped.
pub fn crop_rgba(rgba: &[u8], width: usize, height: usize, x: usize, y: usize, w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let x = x.min(width);
    let y = y.min(height);
    let w = w.min(width - x);
    let h = h.min(height - y);
    let mut out = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        let start = (row * width + x) * 4;
        out.extend_from_slice(&rgba[start..start + w * 4]);
    }
    (out, w, h)
}

pub fn save_png(path: &Path, rgba: &[u8], width: usize, height: usize) -> Result<(), String> {
    if width == 0 || height == 0 || rgba.len() != width * height * 4 {
        return Err("empty or inconsistent image".into());
    }
    image::save_buffer(path, rgba, width as u32, height as u32, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: usize, h: usize) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                v.extend_from_slice(&[x as u8, y as u8, 7, 255]);
            }
        }
        v
    }

    #[test]
    fn crop_takes_the_requested_pixels() {
        let img = gradient(8, 6);
        let (c, w, h) = crop_rgba(&img, 8, 6, 2, 1, 3, 2);
        assert_eq!((w, h, c.len()), (3, 2, 24));
        assert_eq!(&c[0..4], &[2, 1, 7, 255], "first pixel is (2,1)");
        assert_eq!(&c[20..24], &[4, 2, 7, 255], "last pixel is (4,2)");
    }

    #[test]
    fn crop_is_clamped_to_the_image() {
        let img = gradient(4, 4);
        let (c, w, h) = crop_rgba(&img, 4, 4, 3, 3, 10, 10);
        assert_eq!((w, h, c.len()), (1, 1, 4));
        assert_eq!(crop_rgba(&img, 4, 4, 9, 9, 2, 2).1, 0);
    }

    #[test]
    fn png_round_trip() {
        let dir = std::env::temp_dir().join("openelio_png_test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.png");
        let img = gradient(5, 3);
        save_png(&p, &img, 5, 3).unwrap();
        let back = image::open(&p).unwrap().to_rgba8();
        assert_eq!((back.width(), back.height()), (5, 3));
        assert_eq!(back.as_raw(), &img);
        assert!(save_png(&p, &img, 4, 3).is_err());
    }
}
