use std::{fmt, fs, io::Cursor, path::Path};

use anyhow::{Context, Result};
use image::{
    codecs::jpeg::JpegEncoder, imageops::FilterType, DynamicImage, ExtendedColorType, ImageDecoder,
    ImageFormat, ImageReader, Limits, RgbImage,
};
use rand::{distr::Alphanumeric, Rng};

use crate::{config::Config, db::ImageRow};

/// Longest edge of the image shown in the lightbox.
pub const MAX_DISPLAY_EDGE: u32 = 2000;
/// Longest edge of the image used in the grid.
pub const MAX_THUMB_EDGE: u32 = 800;
const DISPLAY_QUALITY: u8 = 88;
const THUMB_QUALITY: u8 = 84;

#[derive(Debug)]
pub enum IngestError {
    Invalid(&'static str),
    Internal(anyhow::Error),
}

impl fmt::Display for IngestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            Self::Internal(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for IngestError {}

pub fn new_id() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(12)
        .map(char::from)
        .collect()
}

pub fn is_valid_id(id: &str) -> bool {
    id.len() == 12 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

pub fn ingest(bytes: &[u8], id: &str, config: &Config) -> Result<ImageRow, IngestError> {
    if bytes.len() > config.max_upload_bytes {
        return Err(IngestError::Invalid("file is too large"));
    }

    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| IngestError::Invalid("could not read image"))?;

    match reader.format() {
        Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP) => {}
        _ => {
            return Err(IngestError::Invalid(
                "only JPEG, PNG and WebP images are supported",
            ))
        }
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(768 * 1024 * 1024);
    reader.limits(limits);

    let mut decoder = reader
        .into_decoder()
        .map_err(|_| IngestError::Invalid("could not decode image"))?;
    let orientation = decoder
        .orientation()
        .map_err(|_| IngestError::Invalid("could not decode image"))?;
    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|_| IngestError::Invalid("could not decode image"))?;
    image.apply_orientation(orientation);

    store_image(image, id, config)
}

pub fn store_image(
    image: DynamicImage,
    id: &str,
    config: &Config,
) -> Result<ImageRow, IngestError> {
    let display = fit(&image, MAX_DISPLAY_EDGE);
    let thumb = fit(&image, MAX_THUMB_EDGE);

    let media_path = config.media_dir.join(format!("{id}.jpg"));
    let thumb_path = config.thumb_dir.join(format!("{id}.jpg"));

    write_jpeg(&display, &media_path, DISPLAY_QUALITY).map_err(IngestError::Internal)?;

    if let Err(error) = write_jpeg(&thumb, &thumb_path, THUMB_QUALITY) {
        let _ = fs::remove_file(&media_path);
        return Err(IngestError::Internal(error));
    }

    Ok(ImageRow {
        id: id.to_string(),
        width: display.width(),
        height: display.height(),
        thumb_width: thumb.width(),
        thumb_height: thumb.height(),
    })
}

pub fn remove_files(config: &Config, id: &str) {
    let _ = fs::remove_file(config.media_dir.join(format!("{id}.jpg")));
    let _ = fs::remove_file(config.thumb_dir.join(format!("{id}.jpg")));
}

fn fit(image: &DynamicImage, max_edge: u32) -> DynamicImage {
    if image.width() <= max_edge && image.height() <= max_edge {
        return image.clone();
    }
    image.resize(max_edge, max_edge, FilterType::Lanczos3)
}

fn write_jpeg(image: &DynamicImage, path: &Path, quality: u8) -> Result<()> {
    let rgb = flatten_to_rgb(image);
    let mut buffer = Vec::new();

    let mut encoder = JpegEncoder::new_with_quality(&mut buffer, quality);
    encoder.encode(
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
        ExtendedColorType::Rgb8,
    )?;

    write_atomic(path, &buffer)
}

/// JPEG has no alpha channel. The site background is black, so transparent
/// pixels are composited onto black instead of being turned into garbage.
fn flatten_to_rgb(image: &DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }

    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut rgb = RgbImage::new(width, height);

    for (destination, source) in rgb.pixels_mut().zip(rgba.pixels()) {
        let alpha = source[3] as f32 / 255.0;
        destination[0] = (source[0] as f32 * alpha).round() as u8;
        destination[1] = (source[1] as f32 * alpha).round() as u8;
        destination[2] = (source[2] as f32 * alpha).round() as u8;
    }

    rgb
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes).with_context(|| format!("writing {}", temporary.display()))?;
    fs::rename(&temporary, path).with_context(|| format!("renaming to {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn test_config(directory: &Path) -> Config {
        Config {
            bind: "127.0.0.1:0".parse().unwrap(),
            data_dir: directory.to_path_buf(),
            media_dir: directory.join("media"),
            thumb_dir: directory.join("thumbs"),
            admin_user: "admin".into(),
            admin_password: "secret".into(),
            admin_password_generated: false,
            site_title: "imgbored".into(),
            site_icon_path: None,
            max_upload_bytes: 10 * 1024 * 1024,
            seed_demo: false,
            seed_count: 0,
        }
    }

    #[test]
    fn downscales_and_keeps_aspect_ratio() {
        let directory = tempfile::tempdir().unwrap();
        let config = test_config(directory.path());
        fs::create_dir_all(&config.media_dir).unwrap();
        fs::create_dir_all(&config.thumb_dir).unwrap();

        let image = RgbaImage::from_pixel(3000, 1000, Rgba([10, 20, 30, 255]));
        let mut png = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();

        let row = ingest(&png, "abcdefghijkl", &config).unwrap();

        assert_eq!((row.width, row.height), (2000, 667));
        assert_eq!((row.thumb_width, row.thumb_height), (800, 267));
        assert!(config.media_dir.join("abcdefghijkl.jpg").exists());
        assert!(config.thumb_dir.join("abcdefghijkl.jpg").exists());

        let decoded = ImageReader::open(config.media_dir.join("abcdefghijkl.jpg"))
            .unwrap()
            .decode()
            .unwrap();
        assert_eq!((decoded.width(), decoded.height()), (2000, 667));
    }

    #[test]
    fn rejects_unsupported_formats() {
        let directory = tempfile::tempdir().unwrap();
        let config = test_config(directory.path());
        fs::create_dir_all(&config.media_dir).unwrap();
        fs::create_dir_all(&config.thumb_dir).unwrap();

        let error = ingest(b"not an image", "abcdefghijkl", &config).unwrap_err();
        assert!(matches!(error, IngestError::Invalid(_)));
    }

    #[test]
    fn composites_transparency_onto_black() {
        let directory = tempfile::tempdir().unwrap();
        let config = test_config(directory.path());
        fs::create_dir_all(&config.media_dir).unwrap();
        fs::create_dir_all(&config.thumb_dir).unwrap();

        let mut image = RgbaImage::from_pixel(128, 128, Rgba([255, 0, 0, 0]));
        image.put_pixel(64, 64, Rgba([255, 255, 255, 255]));

        let row = store_image(DynamicImage::ImageRgba8(image), "abcdefghijkl", &config).unwrap();
        assert_eq!((row.width, row.height), (128, 128));

        let decoded = ImageReader::open(config.media_dir.join("abcdefghijkl.jpg"))
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8();

        let corner = decoded.get_pixel(0, 0);
        assert!(corner[0] < 16 && corner[1] < 16 && corner[2] < 16);

        let center = decoded.get_pixel(64, 64);
        assert!(center[0] > 230 && center[1] > 230 && center[2] > 230);
    }

    #[test]
    fn validates_ids() {
        assert!(is_valid_id("abcdEFGH1234"));
        assert!(!is_valid_id("../../etc/passwd"));
        assert!(!is_valid_id("short"));
    }
}
