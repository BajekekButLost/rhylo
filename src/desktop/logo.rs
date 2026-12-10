use std::sync::OnceLock;

use image::RgbaImage;

const LIGHT_PNG: &[u8] = include_bytes!("../../assets/logo/png/light-256.png");
const DARK_PNG: &[u8] = include_bytes!("../../assets/logo/png/dark-256.png");

pub const DARK_BELOW: f32 = 0.40;
pub const LIGHT_ABOVE: f32 = 0.48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Variant {
    #[default]
    Light,
    Dark,
}

impl Variant {
    pub fn pick(self, lightness: Option<f32>) -> Self {
        match lightness {
            None => Variant::Light,
            Some(l) if l < DARK_BELOW => Variant::Dark,
            Some(l) if l > LIGHT_ABOVE => Variant::Light,
            Some(_) => self,
        }
    }

    pub fn image(self) -> &'static RgbaImage {
        static LIGHT: OnceLock<RgbaImage> = OnceLock::new();
        static DARK: OnceLock<RgbaImage> = OnceLock::new();
        let (cell, bytes) = match self {
            Variant::Light => (&LIGHT, LIGHT_PNG),
            Variant::Dark => (&DARK, DARK_PNG),
        };
        cell.get_or_init(|| {
            image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                .map(|i| i.to_rgba8())
                .unwrap_or_else(|_| RgbaImage::new(1, 1))
        })
    }

    pub fn window_icon(self) -> Option<winit::window::Icon> {
        let img = self.image();
        winit::window::Icon::from_rgba(img.as_raw().clone(), img.width(), img.height()).ok()
    }
}

fn linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn lightness(img: &RgbaImage) -> Option<f32> {
    let small = image::imageops::resize(img, 32, 32, image::imageops::FilterType::Triangle);
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for p in small.pixels() {
        let a = p[3] as f32 / 255.0;
        if a <= 0.0 {
            continue;
        }
        let y = 0.2126 * linear(p[0]) + 0.7152 * linear(p[1]) + 0.0722 * linear(p[2]);
        let l = if y > 216.0 / 24389.0 { 1.16 * y.cbrt() - 0.16 } else { y * 24389.0 / 2700.0 };
        sum += l * a;
        weight += a;
    }
    (weight > 0.0).then(|| (sum / weight).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(v: u8) -> RgbaImage {
        RgbaImage::from_pixel(8, 8, image::Rgba([v, v, v, 255]))
    }

    #[test]
    fn lightness_spans_black_to_white() {
        assert!(lightness(&solid(0)).unwrap() < 0.01);
        assert!(lightness(&solid(255)).unwrap() > 0.99);
        let grey = lightness(&solid(119)).unwrap();
        assert!((grey - 0.5).abs() < 0.02);
    }

    #[test]
    fn no_art_is_light() {
        assert_eq!(Variant::Dark.pick(None), Variant::Light);
    }

    #[test]
    fn borderline_keeps_the_current_variant() {
        let mid = (DARK_BELOW + LIGHT_ABOVE) / 2.0;
        assert_eq!(Variant::Light.pick(Some(mid)), Variant::Light);
        assert_eq!(Variant::Dark.pick(Some(mid)), Variant::Dark);
        assert_eq!(Variant::Light.pick(Some(DARK_BELOW - 0.01)), Variant::Dark);
        assert_eq!(Variant::Dark.pick(Some(LIGHT_ABOVE + 0.01)), Variant::Light);
    }

    #[test]
    fn embedded_logos_decode() {
        for v in [Variant::Light, Variant::Dark] {
            assert_eq!(v.image().dimensions(), (256, 256));
            assert!(v.window_icon().is_some());
        }
    }
}
