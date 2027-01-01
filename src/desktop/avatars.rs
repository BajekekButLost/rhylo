use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use image::RgbaImage;
use winit::event_loop::EventLoopProxy;

use super::UserEvent;

const SIDE: u32 = 128;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 256;

enum Slot {
    Loading,
    Ready(Arc<RgbaImage>),
    Failed,
}

static SLOTS: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Default::default);
static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(crate::providers::http_client);
static WAKE: OnceLock<EventLoopProxy<UserEvent>> = OnceLock::new();

pub fn set_waker(proxy: EventLoopProxy<UserEvent>) {
    let _ = WAKE.set(proxy);
}

pub fn id(url: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    h.finish() | 1 << 63
}

pub fn get(url: &str) -> Option<Arc<RgbaImage>> {
    if !url.starts_with("https://") {
        return None;
    }
    let mut slots = SLOTS.lock().ok()?;
    match slots.get(url) {
        Some(Slot::Ready(img)) => return Some(img.clone()),
        Some(_) => return None,
        None => {}
    }
    let handle = tokio::runtime::Handle::try_current().ok()?;
    if slots.len() >= MAX_ENTRIES {
        slots.retain(|_, s| matches!(s, Slot::Loading));
    }
    slots.insert(url.to_string(), Slot::Loading);
    let url = url.to_string();
    handle.spawn(async move {
        let slot = match fetch(&url).await {
            Some(img) => Slot::Ready(Arc::new(img)),
            None => {
                log::debug!("could not load the avatar {url}");
                Slot::Failed
            }
        };
        if let Ok(mut slots) = SLOTS.lock() {
            slots.insert(url, slot);
        }
        if let Some(proxy) = WAKE.get() {
            let _ = proxy.send_event(UserEvent::Avatar);
        }
    });
    None
}

async fn fetch(url: &str) -> Option<RgbaImage> {
    let mut res = CLIENT.get(url).send().await.ok()?.error_for_status().ok()?;
    if res.content_length().is_some_and(|n| n as usize > MAX_BYTES) {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_BYTES {
            return None;
        }
    }
    tokio::task::spawn_blocking(move || circle(&bytes)).await.ok()?
}

fn circle(bytes: &[u8]) -> Option<RgbaImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let side = img.width().min(img.height());
    if side == 0 {
        return None;
    }
    let square = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
    let mut out = square.resize_exact(SIDE, SIDE, image::imageops::FilterType::Lanczos3).to_rgba8();
    let r = SIDE as f32 / 2.0;
    for (x, y, p) in out.enumerate_pixels_mut() {
        let d = ((x as f32 + 0.5 - r).powi(2) + (y as f32 + 0.5 - r).powi(2)).sqrt();
        let cover = (r - d).clamp(0.0, 1.0);
        p[3] = (p[3] as f32 * cover).round() as u8;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_to_a_soft_circle() {
        let src = RgbaImage::from_pixel(200, 100, image::Rgba([10, 20, 30, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(src).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let out = circle(&png).unwrap();
        assert_eq!(out.dimensions(), (SIDE, SIDE));
        assert_eq!(out.get_pixel(0, 0)[3], 0);
        assert_eq!(out.get_pixel(SIDE / 2, SIDE / 2)[3], 255);
    }

    #[test]
    fn ignores_plain_http() {
        assert!(get("http://example.com/a.png").is_none());
    }
}
