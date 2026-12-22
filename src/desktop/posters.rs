use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use image::RgbaImage;
use winit::event_loop::EventLoopProxy;

use super::UserEvent;

const SIDE: u32 = 384;
const COLS: u32 = 8;
const ROWS: u32 = 5;
const TILES: u32 = COLS * ROWS;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const CROP_BIAS: f32 = 0.35;

pub const SIZE: (u32, u32) = (SIDE * COLS, SIDE * ROWS);

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(crate::providers::http_client);

pub fn origin(tile: u32) -> (u32, u32) {
    (tile % COLS * SIDE, tile / COLS % ROWS * SIDE)
}

pub fn uv(tile: u32) -> [f32; 4] {
    let (x, y) = origin(tile);
    let (w, h) = (SIZE.0 as f32, SIZE.1 as f32);
    let side = SIDE as f32 - 1.0;
    [(x as f32 + 0.5) / w, (y as f32 + 0.5) / h, side / w, side / h]
}

#[derive(Default)]
pub struct Uploads {
    pub fresh: Vec<(u32, Arc<RgbaImage>)>,
    pub release: bool,
}

enum State {
    Loading,
    Loaded(Arc<RgbaImage>),
    Placed(u32),
    Failed,
}

struct Entry {
    state: State,
    seen: u64,
}

type Inbox = Arc<Mutex<Vec<(String, Option<Arc<RgbaImage>>)>>>;

#[derive(Default)]
pub struct Posters {
    entries: HashMap<String, Entry>,
    inbox: Inbox,
    proxy: Option<EventLoopProxy<UserEvent>>,
    frame: u64,
    used: bool,
    uploads: Uploads,
}

impl Posters {
    pub fn wake_with(&mut self, proxy: EventLoopProxy<UserEvent>) {
        self.proxy = Some(proxy);
    }

    pub fn keep(&mut self) {
        self.used = true;
    }

    pub fn hand_over(&mut self, to: &mut Uploads) {
        if std::mem::take(&mut self.uploads.release) {
            to.fresh.clear();
            to.release = true;
        }
        to.fresh.append(&mut self.uploads.fresh);
    }

    pub fn begin(&mut self) {
        if !std::mem::take(&mut self.used) && !self.entries.is_empty() {
            self.entries.clear();
            self.inbox = Inbox::default();
            self.uploads.fresh.clear();
            self.uploads.release = true;
        }
        self.frame += 1;
        let arrived = self.inbox.lock().map(|mut i| std::mem::take(&mut *i)).unwrap_or_default();
        for (source, img) in arrived {
            if let Some(e) = self.entries.get_mut(&source) {
                e.state = img.map_or(State::Failed, State::Loaded);
            }
        }
    }

    pub fn get(&mut self, source: &str) -> Option<u32> {
        let frame = self.frame;
        if !self.entries.contains_key(source) {
            self.entries.insert(source.to_string(), Entry { state: State::Loading, seen: frame });
            self.load(source);
            return None;
        }
        let img = match self.entries.get_mut(source) {
            Some(e) => {
                e.seen = frame;
                match &e.state {
                    State::Placed(tile) => return Some(*tile),
                    State::Loaded(img) => img.clone(),
                    State::Loading | State::Failed => return None,
                }
            }
            None => return None,
        };
        let tile = self.free_tile()?;
        self.uploads.fresh.push((tile, img));
        if let Some(e) = self.entries.get_mut(source) {
            e.state = State::Placed(tile);
        }
        Some(tile)
    }

    fn free_tile(&mut self) -> Option<u32> {
        let taken: Vec<u32> = self.entries.values().filter_map(|e| if let State::Placed(t) = e.state { Some(t) } else { None }).collect();
        if let Some(tile) = (0..TILES).find(|t| !taken.contains(t)) {
            return Some(tile);
        }
        let frame = self.frame;
        let oldest = self
            .entries
            .iter()
            .filter(|(_, e)| matches!(e.state, State::Placed(_)) && e.seen + 1 < frame)
            .min_by_key(|(_, e)| e.seen)
            .map(|(k, _)| k.clone())?;
        match self.entries.remove(&oldest)?.state {
            State::Placed(tile) => Some(tile),
            _ => None,
        }
    }

    fn load(&self, source: &str) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        let source = source.to_string();
        let inbox = self.inbox.clone();
        let proxy = self.proxy.clone();
        handle.spawn(async move {
            let img = fetch(&source).await.map(Arc::new);
            if let Ok(mut inbox) = inbox.lock() {
                inbox.push((source, img));
            }
            if let Some(proxy) = proxy {
                let _ = proxy.send_event(UserEvent::Avatar);
            }
        });
    }
}

async fn fetch(source: &str) -> Option<RgbaImage> {
    let bytes = if source.starts_with("https://") {
        let mut res = CLIENT.get(source).send().await.ok()?.error_for_status().ok()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await.ok()? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > MAX_BYTES {
                return None;
            }
        }
        bytes
    } else {
        tokio::fs::read(source).await.ok()?
    };
    tokio::task::spawn_blocking(move || square(&bytes)).await.ok()?
}

fn square(bytes: &[u8]) -> Option<RgbaImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let side = img.width().min(img.height());
    if side == 0 {
        return None;
    }
    let y = ((img.height() - side) as f32 * CROP_BIAS) as u32;
    let cut = img.crop_imm((img.width() - side) / 2, y, side, side);
    let mut out = cut.resize_exact(SIDE, SIDE, image::imageops::FilterType::Triangle).to_rgba8();
    for p in out.pixels_mut() {
        let a = p[3] as u32;
        for c in 0..3 {
            p[c] = (p[c] as u32 * a / 255) as u8;
        }
        p[3] = 255;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_stay_inside_the_sheet() {
        for tile in 0..TILES {
            let (x, y) = origin(tile);
            assert!(x + SIDE <= SIZE.0 && y + SIDE <= SIZE.1);
            let [u, v, w, h] = uv(tile);
            assert!(u > 0.0 && v > 0.0 && u + w < 1.0 && v + h < 1.0);
        }
        assert_eq!(origin(TILES - 1), (SIZE.0 - SIDE, SIZE.1 - SIDE));
    }

    #[test]
    fn crops_posters_to_opaque_squares() {
        let src = RgbaImage::from_pixel(60, 120, image::Rgba([200, 100, 50, 128]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(src).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let out = square(&png).unwrap();
        assert_eq!(out.dimensions(), (SIDE, SIDE));
        assert_eq!(out.get_pixel(10, 10).0, [100, 50, 25, 255]);
    }

    #[test]
    fn reuses_the_tile_seen_longest_ago() {
        let mut p = Posters { frame: 10, ..Default::default() };
        for t in 0..TILES {
            p.entries.insert(t.to_string(), Entry { state: State::Placed(t), seen: if t == 7 { 2 } else { 10 } });
        }
        assert_eq!(p.free_tile(), Some(7));
        assert_eq!(p.free_tile(), Some(7));
        p.entries.insert("again".into(), Entry { state: State::Placed(7), seen: 10 });
        assert_eq!(p.free_tile(), None);
    }
}
