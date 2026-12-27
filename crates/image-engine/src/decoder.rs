use image::{ImageReader, Limits, RgbaImage, imageops::FilterType};
use std::io::Cursor;

fn reader(bytes: &[u8]) -> Result<ImageReader<Cursor<&[u8]>>, String> {
    ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())
}

pub(crate) fn dimensions(bytes: &[u8]) -> Result<(u32, u32), String> {
    let input = reader(bytes)?;
    let jpeg = input.format() == Some(image::ImageFormat::Jpeg);
    let (w, h) = input.into_dimensions().map_err(|e| e.to_string())?;
    checked_dimensions(w, h, jpeg)
}

fn checked_dimensions(w: u32, h: u32, jpeg: bool) -> Result<(u32, u32), String> {
    // Tall JPEG strips decode to at most 120 MB of RGB under the 128 MiB limit.
    let max_pixels = if jpeg && w <= 2048 && h > 8 * w {
        40_000_000
    } else {
        24_000_000
    };
    if w == 0 || h == 0 || w > 16384 || h > 65535 || u64::from(w) * u64::from(h) > max_pixels {
        return Err("Слишком большая страница".into());
    }
    Ok((w, h))
}

fn original(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    dimensions(bytes)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(65535);
    limits.max_alloc = Some(128 << 20);
    let mut input = reader(bytes)?;
    input.limits(limits);
    input.decode().map_err(|e| e.to_string())
}

// Convert each strip directly from the decoder's native pixel format. This
// avoids holding both a full-height RGBA buffer and its render tiles.
pub(crate) fn strips<T>(
    bytes: &[u8],
    mut convert: impl FnMut(RgbaImage) -> T,
) -> Result<Vec<T>, String> {
    let img = original(bytes)?;
    if img.height() <= 3072 {
        return Ok(vec![convert(img.into_rgba8())]);
    }
    Ok((0..img.height())
        .step_by(2048)
        .map(|y| {
            img.crop_imm(0, y, img.width(), 2048.min(img.height() - y))
                .into_rgba8()
        })
        .map(convert)
        .collect())
}

pub(crate) fn decode(bytes: &[u8], width: Option<u32>) -> Result<RgbaImage, String> {
    let img = original(bytes)?;
    let (w, h) = (img.width(), img.height());
    let Some(width) = width else {
        return Ok(img.into_rgba8());
    };
    let max_height = if width <= 320 { 512 } else { 32768 };
    let scale = (width as f64 / w as f64)
        .min(max_height as f64 / h as f64)
        .min((4_000_000.0 / (w as f64 * h as f64)).sqrt());
    let result = if scale < 1.0 {
        img.resize_exact(
            ((w as f64 * scale) as u32).max(1),
            ((h as f64 * scale) as u32).max(1),
            FilterType::Triangle,
        )
    } else {
        img
    };
    Ok(result.into_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tall_pages_stay_bounded_and_keep_the_final_row() {
        for h in [38425, 47060, 45725, 56083, 56675] {
            assert_eq!(checked_dimensions(690, h, true).unwrap(), (690, h));
        }
        assert!(checked_dimensions(690, 56675, false).is_err());
        assert!(checked_dimensions(690, 60000, true).is_err());
        assert!(checked_dimensions(5000, 5000, true).is_err());
        assert!(checked_dimensions(1, 65536, true).is_err());

        let mut img = image::RgbImage::new(8, 56675);
        img.put_pixel(7, 56674, image::Rgb([11, 22, 33]));
        let mut data = Cursor::new(Vec::new());
        img.write_to(&mut data, image::ImageFormat::Png).unwrap();
        let parts = strips(data.get_ref(), |v| v).unwrap();
        assert_eq!(parts.iter().map(|p| p.height()).sum::<u32>(), 56675);
        assert!(parts.iter().all(|p| p.width() == 8 && p.height() <= 2048));
        let end = parts.last().unwrap();
        assert_eq!(end.get_pixel(7, end.height() - 1).0, [11, 22, 33, 255]);
    }
    #[test]
    fn respects_width_and_rejects_garbage() {
        let mut encoded = Cursor::new(vec![]);
        RgbaImage::new(80, 200)
            .write_to(&mut encoded, image::ImageFormat::Png)
            .unwrap();
        assert_eq!(
            decode(encoded.get_ref(), Some(40)).unwrap().dimensions(),
            (40, 100)
        );
        assert!(decode(b"no image", Some(20)).is_err());
    }
    #[test]
    fn original_page_keeps_wide_and_tall_pixel_detail() {
        let mut page = image::GrayImage::new(1536, 3072);
        page.put_pixel(1534, 3011, image::Luma([255]));
        let mut encoded = Cursor::new(vec![]);
        page.write_to(&mut encoded, image::ImageFormat::Png)
            .unwrap();
        let decoded = decode(encoded.get_ref(), None).unwrap();
        assert_eq!(decoded.dimensions(), (1536, 3072));
        assert_eq!(decoded.get_pixel(1534, 3011).0, [255; 4]);
        assert_eq!(decoded.get_pixel(1535, 3011).0, [0, 0, 0, 255]);
    }
}
