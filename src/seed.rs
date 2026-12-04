use std::f32::consts::TAU;

use anyhow::{Context, Result};
use image::{Rgba, RgbaImage};
use rand::Rng;
use sqlx::SqlitePool;
use tokio::task::{JoinError, JoinSet};

use crate::{config::Config, db, images};

/// Abstract demo artwork, generated once on the first start so the board never
/// launches empty. Everything goes through the same ingest path as uploads.
pub async fn seed(config: &Config, pool: &SqlitePool, count: usize) -> Result<()> {
    if count == 0 {
        return Ok(());
    }

    tracing::info!("generating {count} demo images");
    let mut tasks = JoinSet::new();
    let mut inserted = 0usize;

    for _ in 0..count {
        if tasks.len() >= 4 {
            if let Some(result) = tasks.join_next().await {
                persist(result, pool).await?;
                inserted += 1;
                log_progress(inserted, count);
            }
        }

        let config = config.clone();
        tasks.spawn_blocking(move || build(&config));
    }

    while let Some(result) = tasks.join_next().await {
        persist(result, pool).await?;
        inserted += 1;
        log_progress(inserted, count);
    }

    tracing::info!("created {inserted} demo images");
    Ok(())
}

fn log_progress(inserted: usize, count: usize) {
    if inserted.is_multiple_of(10) || inserted == count {
        tracing::info!("demo images: {inserted}/{count}");
    }
}

async fn persist(
    result: std::result::Result<std::result::Result<db::ImageRow, images::IngestError>, JoinError>,
    pool: &SqlitePool,
) -> Result<()> {
    let row = result.context("demo image task panicked")??;
    db::insert_image(pool, &row).await
}

fn build(config: &Config) -> Result<db::ImageRow, images::IngestError> {
    let mut rng = rand::rng();
    let (width, height) = dimensions(&mut rng);
    let image = image::DynamicImage::ImageRgba8(render(&mut rng, width, height));
    let id = images::new_id();
    images::store_image(image, &id, config)
}

fn dimensions(rng: &mut impl Rng) -> (u32, u32) {
    const RATIOS: &[(u32, u32)] = &[
        (1, 1),
        (3, 2),
        (2, 3),
        (4, 5),
        (5, 4),
        (16, 9),
        (9, 16),
        (21, 9),
        (3, 4),
        (2, 1),
        (5, 7),
        (7, 5),
        (4, 3),
        (3, 5),
    ];

    let (ratio_width, ratio_height) = RATIOS[rng.random_range(0..RATIOS.len())];
    let long_edge = rng.random_range(700..=2000);

    let (long_ratio, short_ratio) = if ratio_width >= ratio_height {
        (ratio_width, ratio_height)
    } else {
        (ratio_height, ratio_width)
    };

    let short_edge =
        ((long_edge as f64 * short_ratio as f64 / long_ratio as f64).round() as u32).max(320);

    if ratio_width >= ratio_height {
        (long_edge, short_edge)
    } else {
        (short_edge, long_edge)
    }
}

fn render(rng: &mut impl Rng, width: u32, height: u32) -> RgbaImage {
    let palette = PALETTES[rng.random_range(0..PALETTES.len())];
    let background_from = palette[0];
    let background_to = palette[1];
    let accent = palette[2];
    let secondary = palette[3];

    let angle = rng.random_range(0.0..TAU);
    let (direction_x, direction_y) = (angle.cos(), angle.sin());
    let extent = (width as f32 * direction_x.abs() + height as f32 * direction_y.abs()).max(1.0);

    let mut image = RgbaImage::from_fn(width, height, |x, y| {
        let mut t = ((x as f32 * direction_x + y as f32 * direction_y) / extent).clamp(0.0, 1.0);
        t = t * t * (3.0 - 2.0 * t);
        let mut color = lerp(background_from, background_to, t);

        let normalized_x = (x as f32 / width as f32 - 0.5) * 2.0;
        let normalized_y = (y as f32 / height as f32 - 0.5) * 2.0;
        let vignette =
            1.0 - 0.22 * (normalized_x * normalized_x + normalized_y * normalized_y).min(1.0);
        for channel in &mut color {
            *channel = (*channel as f32 * vignette).round().clamp(0.0, 255.0) as u8;
        }

        Rgba([color[0], color[1], color[2], 255])
    });

    for _ in 0..rng.random_range(2..=5) {
        match rng.random_range(0..3) {
            0 => {
                let radius = rng.random_range(0.12..0.5) * width.min(height) as f32;
                circle(
                    &mut image,
                    rng.random_range(-0.1..1.1) * width as f32,
                    rng.random_range(-0.1..1.1) * height as f32,
                    radius,
                    accent,
                    rng.random_range(0.12..0.34),
                    false,
                );
            }
            1 => {
                let rect_width = rng.random_range(0.12..0.55) * width as f32;
                let rect_height = rng.random_range(0.1..0.5) * height as f32;
                rectangle(
                    &mut image,
                    rng.random_range(0.0..(width as f32 - rect_width).max(1.0)),
                    rng.random_range(0.0..(height as f32 - rect_height).max(1.0)),
                    rect_width,
                    rect_height,
                    secondary,
                    rng.random_range(0.08..0.26),
                );
            }
            _ => {
                let radius = rng.random_range(0.15..0.55) * width.min(height) as f32;
                circle(
                    &mut image,
                    rng.random_range(0.0..1.0) * width as f32,
                    rng.random_range(0.0..1.0) * height as f32,
                    radius,
                    secondary,
                    rng.random_range(0.35..0.6),
                    true,
                );
            }
        }
    }

    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let noise = grain(x, y);
        for channel in 0..3 {
            pixel[channel] = (pixel[channel] as i16 + noise).clamp(0, 255) as u8;
        }
    }

    image
}

fn circle(
    image: &mut RgbaImage,
    center_x: f32,
    center_y: f32,
    radius: f32,
    color: [u8; 3],
    alpha: f32,
    ring: bool,
) {
    let (width, height) = image.dimensions();
    let min_x = ((center_x - radius).floor() as i64).max(0);
    let max_x = ((center_x + radius).ceil() as i64).min(width as i64);
    let min_y = ((center_y - radius).floor() as i64).max(0);
    let max_y = ((center_y + radius).ceil() as i64).min(height as i64);
    let inner = radius - (radius * 0.05).max(3.0);

    for y in min_y..max_y {
        for x in min_x..max_x {
            let dx = x as f32 + 0.5 - center_x;
            let dy = y as f32 + 0.5 - center_y;
            let distance_squared = dx * dx + dy * dy;

            let inside = if ring {
                distance_squared <= radius * radius && distance_squared >= inner * inner
            } else {
                distance_squared <= radius * radius
            };

            if inside {
                blend(image, x as u32, y as u32, color, alpha);
            }
        }
    }
}

fn rectangle(
    image: &mut RgbaImage,
    x0: f32,
    y0: f32,
    rect_width: f32,
    rect_height: f32,
    color: [u8; 3],
    alpha: f32,
) {
    let (width, height) = image.dimensions();
    let min_x = (x0.floor() as i64).max(0);
    let max_x = ((x0 + rect_width).ceil() as i64).min(width as i64);
    let min_y = (y0.floor() as i64).max(0);
    let max_y = ((y0 + rect_height).ceil() as i64).min(height as i64);

    for y in min_y..max_y {
        for x in min_x..max_x {
            blend(image, x as u32, y as u32, color, alpha);
        }
    }
}

fn blend(image: &mut RgbaImage, x: u32, y: u32, color: [u8; 3], alpha: f32) {
    let Some(pixel) = image.get_pixel_mut_checked(x, y) else {
        return;
    };

    for channel in 0..3 {
        pixel[channel] = (pixel[channel] as f32 * (1.0 - alpha) + color[channel] as f32 * alpha)
            .round()
            .clamp(0.0, 255.0) as u8;
    }
}

fn lerp(from: [u8; 3], to: [u8; 3], t: f32) -> [u8; 3] {
    let mut color = [0u8; 3];
    for channel in 0..3 {
        color[channel] = (from[channel] as f32 * (1.0 - t) + to[channel] as f32 * t)
            .round()
            .clamp(0.0, 255.0) as u8;
    }
    color
}

fn grain(x: u32, y: u32) -> i16 {
    let mut hash = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    hash ^= hash >> 13;
    hash = hash.wrapping_mul(0xC2B2_AE3D);
    hash ^= hash >> 16;
    (hash & 0xF) as i16 - 8
}

const PALETTES: &[[[u8; 3]; 4]] = &[
    [
        [24, 32, 64],
        [86, 120, 220],
        [255, 120, 90],
        [255, 220, 150],
    ],
    [
        [20, 48, 50],
        [40, 190, 170],
        [255, 200, 80],
        [250, 250, 250],
    ],
    [[60, 20, 30], [220, 70, 90], [255, 180, 120], [80, 30, 80]],
    [
        [30, 20, 60],
        [150, 80, 220],
        [255, 120, 200],
        [255, 230, 160],
    ],
    [[70, 40, 10], [230, 150, 60], [255, 220, 140], [40, 60, 100]],
    [
        [15, 40, 25],
        [80, 180, 110],
        [230, 240, 180],
        [255, 180, 90],
    ],
    [
        [10, 30, 60],
        [20, 140, 220],
        [255, 255, 255],
        [255, 190, 60],
    ],
    [
        [40, 40, 45],
        [170, 170, 180],
        [240, 240, 245],
        [90, 90, 110],
    ],
    [
        [60, 20, 60],
        [200, 80, 160],
        [255, 210, 120],
        [90, 200, 230],
    ],
    [
        [20, 25, 20],
        [100, 105, 80],
        [225, 175, 105],
        [205, 225, 205],
    ],
    [[40, 10, 10], [200, 60, 50], [255, 200, 120], [40, 40, 60]],
    [[10, 35, 55], [40, 120, 170], [250, 240, 200], [230, 90, 70]],
    [[35, 20, 10], [165, 95, 50], [235, 200, 140], [60, 110, 120]],
    [[20, 20, 40], [90, 90, 200], [255, 140, 90], [220, 240, 255]],
    [
        [10, 45, 45],
        [60, 170, 150],
        [240, 240, 220],
        [255, 140, 80],
    ],
    [
        [50, 25, 30],
        [190, 110, 120],
        [250, 230, 210],
        [80, 140, 190],
    ],
];
