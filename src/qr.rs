use std::path::Path;

pub fn scan_qr_from_file<P: AsRef<Path>>(path: P) -> Result<String, String> {
    let p = path.as_ref();
    if !p.exists() {
        return Err(format!("File does not exist: {}", p.display()));
    }

    let img = image::open(p).map_err(|e| format!("Failed to open image '{}': {e}", p.display()))?;
    scan_qr_from_image(&img)
}

#[allow(dead_code)]
pub fn scan_qr_from_bytes(bytes: &[u8]) -> Result<String, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("Failed to decode image from memory: {e}"))?;
    scan_qr_from_image(&img)
}

pub fn scan_qr_from_rgba(width: u32, height: u32, bytes: &[u8]) -> Result<String, String> {
    let img_buf = image::RgbaImage::from_raw(width, height, bytes.to_vec())
        .ok_or_else(|| "Failed to construct RGBA image buffer".to_string())?;
    let dyn_img = image::DynamicImage::ImageRgba8(img_buf);
    scan_qr_from_image(&dyn_img)
}

fn to_luma_with_white_bg(img: &image::DynamicImage) -> image::GrayImage {
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut gray = image::GrayImage::new(width, height);

    for (x, y, pixel) in rgba.enumerate_pixels() {
        let [r, g, b, a] = pixel.0;
        let alpha = a as f32 / 255.0;
        // Composite over white background
        let comp_r = (r as f32 * alpha + 255.0 * (1.0 - alpha)).round() as u8;
        let comp_g = (g as f32 * alpha + 255.0 * (1.0 - alpha)).round() as u8;
        let comp_b = (b as f32 * alpha + 255.0 * (1.0 - alpha)).round() as u8;
        let luma = (0.299 * comp_r as f32 + 0.587 * comp_g as f32 + 0.114 * comp_b as f32).round() as u8;
        gray.put_pixel(x, y, image::Luma([luma]));
    }
    gray
}

pub fn scan_qr_from_image(img: &image::DynamicImage) -> Result<String, String> {
    let gray = to_luma_with_white_bg(img);
    let mut prepared = rqrr::PreparedImage::prepare(gray.clone());
    let mut grids = prepared.detect_grids();

    // If no grids detected, try inverted colors (for dark mode QR codes: white modules on dark background)
    if grids.is_empty() {
        let mut inverted_gray = gray;
        image::imageops::invert(&mut inverted_gray);
        prepared = rqrr::PreparedImage::prepare(inverted_gray);
        grids = prepared.detect_grids();
    }

    if grids.is_empty() {
        return Err("No QR code detected in the image".to_string());
    }

    let mut last_err = None;
    for grid in grids {
        let mut buf = Vec::new();
        match grid.decode_to(&mut buf) {
            Ok(_) => {
                let s = String::from_utf8(buf).map_err(|e| format!("QR code content is not valid UTF-8: {e}"))?;
                return Ok(s);
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
    }

    Err(format!("Found QR code grid but failed to decode: {:?}", last_err))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scan_qr_if_configured() {
        if let Ok(path) = std::env::var("TOTP_TEST_QR_PATH") {
            if std::path::Path::new(&path).exists() {
                let res = scan_qr_from_file(&path).expect("Should decode test OTP image");
                assert!(res.starts_with("otpauth://totp/"));
            }
        }
    }

    #[test]
    fn test_scan_nonexistent_file() {
        assert!(scan_qr_from_file("nonexistent_test_qr_image_12345.png").is_err());
    }
}
