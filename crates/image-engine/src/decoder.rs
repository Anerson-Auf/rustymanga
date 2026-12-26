use image::{ImageReader, Limits, RgbaImage, imageops::FilterType};
use std::io::Cursor;

fn reader(bytes: &[u8]) -> Result<ImageReader<Cursor<&[u8]>>, String> {
    ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())
}

pub(crate) fn dimensions(bytes: &[u8]) -> Result<(u32, u32), String> {
    let (w, h) = reader(bytes)?
        .into_dimensions()
        .map_err(|e| e.to_string())?;
    if w == 0 || h == 0 || w > 16384 || h > 65535 || u64::from(w) * u64::from(h) > 24_000_000 {
        return Err("Слишком большая страница".into());
    }
    Ok((w, h))
}

pub(crate) fn decode(bytes: &[u8], width: Option<u32>) -> Result<RgbaImage, String> {
    let (w, h) = dimensions(bytes)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(65535);
    limits.max_alloc = Some(128 << 20);
    let mut input = reader(bytes)?;
    input.limits(limits);
    let img = input.decode().map_err(|e| e.to_string())?;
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
