use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use super::hls;
use super::player::{Source, Spec};
use super::store::{Found, VideoMeta, write_atomic};

pub const DIR: &str = "artwork";
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;
const STAGING: &str = ".staging";
const CARD: &str = "art.json";
const POSTER: &str = "poster.png";
const POSTER_SIDE: u32 = 480;
const MAX_FPS: f32 = 60.0;
const MAX_LONG: f64 = 4096.0;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(900);
const STALE_STAGING: Duration = Duration::from_secs(86_400);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub file: String,
    pub from: String,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    #[serde(default)]
    pub matrix: Matrix,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Matrix {
    #[default]
    Auto,
    Bt601,
    Bt709,
}

impl Matrix {
    pub fn name(self) -> &'static str {
        match self {
            Matrix::Auto => "auto",
            Matrix::Bt601 => "bt601",
            Matrix::Bt709 => "bt709",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artwork {
    pub id: String,
    pub album: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub square: Option<Clip>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tall: Option<Clip>,
    pub added_at: u64,
}

impl Artwork {
    pub fn clip(&self) -> Option<&Clip> {
        self.square.as_ref().or(self.tall.as_ref())
    }
}

#[derive(Debug)]
struct Staging {
    dir: PathBuf,
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[derive(Debug, Clone)]
pub struct Draft {
    pub path: PathBuf,
    pub clip: Clip,
    staging: Arc<Staging>,
}

impl Draft {
    pub fn is_tall(&self) -> bool {
        (self.clip.width as f32) < self.clip.height as f32 * 0.9
    }

    #[cfg(test)]
    pub fn sample(width: u32, height: u32) -> Self {
        let dir = std::env::temp_dir().join(format!("rhylo-sample-{}", fresh_id()));
        Self {
            path: dir.join("x.mp4"),
            clip: Clip {
                file: String::new(),
                from: "x.mp4".into(),
                width,
                height,
                fps: 30.0,
                matrix: Matrix::Auto,
            },
            staging: Arc::new(Staging { dir }),
        }
    }

    fn poster(&self) -> PathBuf {
        self.staging.dir.join(POSTER)
    }

    fn owned(&self) -> bool {
        self.path.starts_with(&self.staging.dir)
    }
}

#[derive(Debug, Clone)]
pub struct Shelf {
    dir: PathBuf,
}

static REDIRECT: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

pub fn redirect(dir: Option<PathBuf>) {
    *REDIRECT.write().unwrap_or_else(|e| e.into_inner()) = dir;
}

impl Default for Shelf {
    fn default() -> Self {
        let elsewhere = REDIRECT.read().unwrap_or_else(|e| e.into_inner()).clone();
        Self::new(elsewhere.unwrap_or_else(|| crate::config::data_dir().join(DIR)))
    }
}

fn since_epoch() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

fn fresh_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!("{:x}-{:x}", since_epoch().as_nanos(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

impl Shelf {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn entries(&self) -> Vec<Artwork> {
        let Ok(dirs) = fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out: Vec<Artwork> = dirs.flatten().filter_map(|d| self.get(d.file_name().to_str()?)).collect();
        out.sort_by(|a, b| b.added_at.cmp(&a.added_at).then_with(|| a.id.cmp(&b.id)));
        out
    }

    pub fn get(&self, id: &str) -> Option<Artwork> {
        if !valid_id(id) {
            return None;
        }
        let text = fs::read_to_string(self.dir.join(id).join(CARD)).ok()?;
        serde_json::from_str::<Artwork>(&text).ok().filter(|a| a.id == id)
    }

    pub fn clip_path(&self, id: &str, clip: &Clip) -> PathBuf {
        self.dir.join(id).join(&clip.file)
    }

    pub fn poster(&self, id: &str) -> PathBuf {
        self.dir.join(id).join(POSTER)
    }

    pub fn found(&self, id: &str) -> Option<Found> {
        let art = self.get(id)?;
        let master = |clip: Option<&Clip>| {
            let path = self.clip_path(id, clip?);
            path.is_file().then(|| path.to_string_lossy().into_owned())
        };
        let found = Found {
            album_id: id.to_string(),
            square: master(art.square.as_ref()),
            tall: master(art.tall.as_ref()),
        };
        (found.square.is_some() || found.tall.is_some()).then_some(found)
    }

    pub fn remove(&self, id: &str) -> std::io::Result<()> {
        if !valid_id(id) {
            return Ok(());
        }
        match fs::remove_dir_all(self.dir.join(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn sweep(&self) {
        let Ok(dirs) = fs::read_dir(self.dir.join(STAGING)) else { return };
        for d in dirs.flatten() {
            let old = d.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > STALE_STAGING);
            if old {
                let _ = fs::remove_dir_all(d.path());
            }
        }
    }

    fn stage(&self) -> Result<Arc<Staging>, String> {
        let dir = self.dir.join(STAGING).join(fresh_id());
        fs::create_dir_all(&dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        Ok(Arc::new(Staging { dir }))
    }

    pub async fn take(&self, client: &reqwest::Client, location: &str, height: u32) -> Result<Draft, String> {
        let location = location.trim();
        if location.starts_with("http://") || location.starts_with("https://") {
            self.take_url(client, location, height).await
        } else {
            self.take_file(local_path(location)?).await
        }
    }

    async fn take_file(&self, path: PathBuf) -> Result<Draft, String> {
        let meta = tokio::fs::metadata(&path).await.map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "There is no file at that path".to_string(),
            _ => format!("Could not open the file: {e}"),
        })?;
        if meta.is_dir() {
            return Err("That is a folder, choose a video or GIF inside it".into());
        }
        if meta.len() > MAX_BYTES {
            return Err("The file is larger than 512 MB".into());
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        draft(self.stage()?, path, name).await
    }

    async fn take_url(&self, client: &reqwest::Client, url: &str, height: u32) -> Result<Draft, String> {
        let parsed = reqwest::Url::parse(url).map_err(|_| "That is not a valid address".to_string())?;
        let from = parsed.host_str().unwrap_or("the web").trim_start_matches("www.").to_string();
        let mut res = client.get(parsed).timeout(DOWNLOAD_TIMEOUT).send().await.map_err(|_| format!("Could not reach {from}"))?;
        if !res.status().is_success() {
            return Err(format!("{from} answered HTTP {}", res.status().as_u16()));
        }
        if res.content_length().is_some_and(|n| n > MAX_BYTES) {
            return Err("The download is larger than 512 MB".into());
        }
        let base = res.url().clone();
        let staging = self.stage()?;
        let path = staging.dir.join(format!("download.{}", extension(base.path())));
        let mut file = tokio::fs::File::create(&path).await.map_err(|e| format!("Could not save the download: {e}"))?;
        let mut head: Vec<u8> = Vec::new();
        let mut size = 0u64;
        while let Some(chunk) = res.chunk().await.map_err(|_| "The download broke off".to_string())? {
            size += chunk.len() as u64;
            if size > MAX_BYTES {
                return Err("The download is larger than 512 MB".into());
            }
            if head.len() < 1024 {
                head.extend_from_slice(&chunk[..chunk.len().min(1024)]);
                if is_page(&head) {
                    return Err("That link opens a web page. Use a link to the video or GIF itself".into());
                }
            }
            file.write_all(&chunk).await.map_err(|e| format!("Could not save the download: {e}"))?;
        }
        file.flush().await.map_err(|e| format!("Could not save the download: {e}"))?;
        drop(file);
        if !head.starts_with(b"#EXTM3U") {
            return draft(staging, path, from).await;
        }
        let text = tokio::fs::read_to_string(&path).await.map_err(|e| e.to_string())?;
        let variants = hls::variants(&text, base.as_str());
        let stream = hls::choose(&variants, height).map(|v| v.uri.clone()).unwrap_or_else(|| base.to_string());
        if !stream.starts_with("http://") && !stream.starts_with("https://") {
            return Err("That playlist does not lead to a video".into());
        }
        let video = staging.dir.join("stream.mp4");
        let mut cmd = Command::from(crate::tools::ffmpeg());
        cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-protocol_whitelist", "http,https,tcp,tls,crypto", "-i", &stream]);
        cmd.args(["-map", "0:v:0", "-c", "copy", "-movflags", "+faststart", "-fs", &MAX_BYTES.to_string(), "-f", "mp4", "-y"]).arg(&video);
        run(cmd).await.map_err(|e| if e == NEED_FFMPEG { e } else { "Could not download that stream".into() })?;
        draft(staging, video, from).await
    }

    pub async fn add(&self, album: &str, artist: &str, square: Option<Draft>, tall: Option<Draft>) -> Result<Artwork, String> {
        let id = fresh_id();
        let dir = self.dir.join(&id);
        let result = self.fill(&dir, &id, (album, artist), square, tall).await;
        if result.is_err() {
            let _ = fs::remove_dir_all(&dir);
        }
        result.map_err(|e| format!("Could not save the artwork: {e}"))
    }

    async fn fill(&self, dir: &Path, id: &str, (album, artist): (&str, &str), square: Option<Draft>, tall: Option<Draft>) -> Result<Artwork, String> {
        let first = square.as_ref().or(tall.as_ref()).ok_or("there is no video to save")?;
        tokio::fs::create_dir_all(dir).await.map_err(|e| e.to_string())?;
        tokio::fs::copy(first.poster(), dir.join(POSTER)).await.map_err(|e| e.to_string())?;
        let mut art = Artwork {
            id: id.to_string(),
            album: album.to_string(),
            artist: artist.to_string(),
            square: None,
            tall: None,
            added_at: since_epoch().as_secs(),
        };
        if let Some(d) = &square {
            art.square = Some(keep(d, dir, "square").await?);
        }
        if let Some(d) = &tall {
            art.tall = Some(keep(d, dir, "tall").await?);
        }
        let text = serde_json::to_string_pretty(&art).map_err(|e| e.to_string())?;
        write_atomic(&dir.join(CARD), text.as_bytes());
        self.get(id).ok_or_else(|| "the files could not be written".to_string())
    }
}

async fn keep(draft: &Draft, dir: &Path, name: &str) -> Result<Clip, String> {
    let file = format!("{name}.{}", extension(&draft.path.to_string_lossy()));
    let to = dir.join(&file);
    if !(draft.owned() && tokio::fs::rename(&draft.path, &to).await.is_ok()) {
        tokio::fs::copy(&draft.path, &to).await.map_err(|e| e.to_string())?;
    }
    Ok(Clip { file, ..draft.clip.clone() })
}

pub fn local_path(location: &str) -> Result<PathBuf, String> {
    if location.starts_with("file://") {
        return reqwest::Url::parse(location)
            .ok()
            .and_then(|u| u.to_file_path().ok())
            .ok_or_else(|| "That is not a valid file address".to_string());
    }
    if location.contains("://") {
        return Err("The address must start with http:// or https://".into());
    }
    Ok(crate::library::expand_path(location))
}

fn extension(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| (2..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_else(|| "video".to_string())
}

fn is_page(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(head).trim_start_matches('\u{feff}').trim_start().to_ascii_lowercase();
    text.starts_with("<!doctype html") || text.starts_with("<html")
}

const NEED_FFMPEG: &str = "Adding your own artwork needs ffmpeg";

async fn run(mut cmd: Command) -> Result<Vec<u8>, String> {
    let out = cmd.stdin(Stdio::null()).stderr(Stdio::piped()).stdout(Stdio::piped()).kill_on_drop(true).output().await.map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => NEED_FFMPEG.to_string(),
        _ => format!("could not start ffmpeg: {e}"),
    })?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let errors = String::from_utf8_lossy(&out.stderr);
    Err(errors.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg failed").trim().to_string())
}

async fn draft(staging: Arc<Staging>, path: PathBuf, from: String) -> Result<Draft, String> {
    let mut cmd = Command::from(crate::tools::ffprobe());
    cmd.args(["-v", "error", "-select_streams", "v:0", "-count_packets", "-read_intervals", "%+#2", "-show_entries"])
        .arg("stream=width,height,avg_frame_rate,r_frame_rate,nb_read_packets,color_space,pix_fmt:stream_disposition=attached_pic:stream_side_data=rotation")
        .args(["-of", "json"])
        .arg(&path);
    let out = run(cmd).await.map_err(|e| if e == NEED_FFMPEG { e } else { "That file is not a video or GIF".into() })?;
    let probed: Value = serde_json::from_slice(&out).map_err(|_| "That file is not a video or GIF".to_string())?;
    let clip = read_clip(&probed, from)?;
    let (w, h) = fitted((clip.width, clip.height), POSTER_SIDE);
    let mut cmd = Command::from(crate::tools::ffmpeg());
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"]).arg(&path);
    cmd.args(["-map", "0:v:0", "-vf", &format!("thumbnail=30,scale={w}:{h}"), "-frames:v", "1", "-c:v", "png", "-f", "image2", "-update", "1", "-y"]);
    cmd.arg(staging.dir.join(POSTER));
    run(cmd).await.map_err(|e| if e == NEED_FFMPEG { e } else { "ffmpeg cannot play that file".into() })?;
    if !staging.dir.join(POSTER).is_file() {
        return Err("ffmpeg cannot play that file".into());
    }
    Ok(Draft { path, clip, staging })
}

fn rate(text: Option<&str>) -> Option<f32> {
    let (n, d) = text?.split_once('/')?;
    let (n, d): (f32, f32) = (n.parse().ok()?, d.parse().ok()?);
    (d > 0.0 && n / d >= 1.0).then(|| n / d)
}

fn read_clip(probed: &Value, from: String) -> Result<Clip, String> {
    let stream = probed.pointer("/streams/0").ok_or("That file has no video in it")?;
    let number = |k: &str| stream.get(k).and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()));
    let text = |k: &str| stream.get(k).and_then(Value::as_str);
    if stream.pointer("/disposition/attached_pic").and_then(Value::as_u64) == Some(1) {
        return Err("That file has no video in it".into());
    }
    if number("nb_read_packets").unwrap_or(0) < 2 {
        return Err("That is a still picture. Choose a video or an animated image".into());
    }
    let (mut width, mut height) = match (number("width"), number("height")) {
        (Some(w), Some(h)) if w >= 16 && h >= 16 => (w as u32, h as u32),
        _ => return Err("That video is too small".into()),
    };
    let turned = stream
        .get("side_data_list")
        .and_then(Value::as_array)
        .and_then(|l| l.iter().find_map(|d| d.get("rotation").and_then(Value::as_f64)))
        .is_some_and(|r| (r.abs() / 90.0).round() as i64 % 2 == 1);
    if turned {
        std::mem::swap(&mut width, &mut height);
    }
    let rgb = text("pix_fmt").is_some_and(|p| ["rgb", "bgr", "gbr", "pal8", "argb", "abgr", "gray"].iter().any(|k| p.contains(k)));
    let tagged = text("color_space").is_some_and(|c| !c.is_empty() && c != "unknown");
    let matrix = if rgb || tagged {
        Matrix::Auto
    } else if width.min(height) >= 720 {
        Matrix::Bt709
    } else {
        Matrix::Bt601
    };
    Ok(Clip {
        file: String::new(),
        from,
        width,
        height,
        fps: rate(text("avg_frame_rate")).or_else(|| rate(text("r_frame_rate"))).unwrap_or(30.0).min(MAX_FPS),
        matrix,
    })
}

fn fitted((w, h): (u32, u32), short: u32) -> (u32, u32) {
    let (fw, fh) = (w.max(1) as f64, h.max(1) as f64);
    let k = (short as f64 / fw.min(fh)).min(MAX_LONG / fw.max(fh)).min(1.0);
    let even = |v: f64| ((v * k / 2.0).round() as u32 * 2).max(2);
    (even(fw), even(fh))
}

pub fn spec(path: &Path, clip: &Clip, short: u32) -> Spec {
    let (width, height) = fitted((clip.width, clip.height), short);
    Spec {
        source: Source::Own(path.to_path_buf(), clip.matrix),
        meta: VideoMeta {
            width,
            height,
            fps: clip.fps,
            frames: 0,
        },
        save: None,
    }
}

pub fn spec_of(master: &str, short: u32) -> Option<Spec> {
    let path = Path::new(master);
    let name = path.file_name()?.to_str()?;
    let art: Artwork = serde_json::from_str(&fs::read_to_string(path.with_file_name(CARD)).ok()?).ok()?;
    let clip = [art.square, art.tall].into_iter().flatten().find(|c| c.file == name)?;
    path.is_file().then(|| spec(path, &clip, short))
}

pub fn is_local(master: &str) -> bool {
    Path::new(master).is_absolute()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> Shelf {
        Shelf::new(std::env::temp_dir().join(format!("rhylo-artwork-{}", fresh_id())))
    }

    fn probe(json: &str) -> Result<Clip, String> {
        read_clip(&serde_json::from_str(json).unwrap(), "x".into())
    }

    #[test]
    fn reads_moving_pictures_only() {
        let clip = probe(r#"{"streams":[{"width":1080,"height":1920,"avg_frame_rate":"30000/1001","nb_read_packets":"2","pix_fmt":"yuv420p"}]}"#).unwrap();
        assert_eq!((clip.width, clip.height, clip.matrix), (1080, 1920, Matrix::Bt709));
        assert!((clip.fps - 29.97).abs() < 0.01);
        let turned = probe(r#"{"streams":[{"width":1920,"height":1080,"avg_frame_rate":"240/1","nb_read_packets":"2","pix_fmt":"yuv420p","color_space":"bt709","side_data_list":[{"rotation":-90}]}]}"#).unwrap();
        assert_eq!((turned.width, turned.height, turned.fps, turned.matrix), (1080, 1920, 60.0, Matrix::Auto));
        let gif = probe(r#"{"streams":[{"width":200,"height":200,"avg_frame_rate":"0/0","r_frame_rate":"0/0","nb_read_packets":"2","pix_fmt":"bgra"}]}"#).unwrap();
        assert_eq!((gif.fps, gif.matrix), (30.0, Matrix::Auto));
        assert!(probe(r#"{"streams":[{"width":200,"height":200,"nb_read_packets":"1"}]}"#).unwrap_err().contains("still"));
        assert!(probe(r#"{"streams":[{"width":200,"height":200,"nb_read_packets":"2","disposition":{"attached_pic":1}}]}"#).is_err());
        assert!(probe(r#"{"streams":[]}"#).is_err());
    }

    #[test]
    fn fits_the_short_side_without_enlarging() {
        assert_eq!(fitted((3840, 2160), 1080), (1920, 1080));
        assert_eq!(fitted((1080, 1920), 1440), (1080, 1920));
        assert_eq!(fitted((301, 201), 1080), (302, 202));
        assert_eq!(fitted((20000, 1000), 1000), (4096, 204));
    }

    #[test]
    fn tells_paths_and_pages_apart() {
        assert_eq!(local_path("file:///tmp/a%20b.mp4").unwrap(), PathBuf::from("/tmp/a b.mp4"));
        assert_eq!(local_path("/tmp/x.gif").unwrap(), PathBuf::from("/tmp/x.gif"));
        assert!(local_path("ftp://example.com/x.gif").is_err());
        assert!(is_page(b"  <!DOCTYPE html><html>"));
        assert!(!is_page(b"GIF89a"));
        assert_eq!(extension("/a/b/clip.MP4"), "mp4");
        assert_eq!(extension("/a/b/clip"), "video");
        assert_eq!(extension("/a.b/c.d-e"), "video");
    }

    #[test]
    fn refuses_ids_that_leave_the_folder() {
        let shelf = temp();
        assert!(shelf.get("../x").is_none());
        assert!(shelf.found("").is_none());
        assert!(shelf.remove("..").is_ok());
    }

    #[tokio::test]
    #[ignore]
    async fn keeps_copies_of_real_files() {
        let shelf = temp();
        let dir = std::env::temp_dir().join(format!("rhylo-artwork-src-{}", fresh_id()));
        fs::create_dir_all(&dir).unwrap();
        let make = |args: &[&str], name: &str| {
            let path = dir.join(name);
            let ok = crate::tools::ffmpeg().args(["-v", "error", "-f", "lavfi", "-i"]).args(args).arg("-y").arg(&path).status().unwrap();
            assert!(ok.success(), "{name}");
            path.to_string_lossy().into_owned()
        };
        let client = crate::providers::http_client();
        let video = make(&["testsrc2=size=640x480:rate=25:duration=1"], "a.mp4");
        let gif = make(&["testsrc2=size=120x200:rate=10:duration=1"], "b.gif");
        let still = make(&["testsrc2=size=120x200", "-frames:v", "1"], "c.png");
        assert!(shelf.take(&client, &still, 1080).await.unwrap_err().contains("still"));
        assert!(shelf.take(&client, "/nope/nope.mp4", 1080).await.is_err());
        let square = shelf.take(&client, &video, 1080).await.unwrap();
        let tall = shelf.take(&client, &gif, 1080).await.unwrap();
        assert!(!square.is_tall() && tall.is_tall());
        let art = shelf.add("Album", "Artist", Some(square), Some(tall)).await.unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(shelf.entries(), vec![art.clone()]);
        assert!(shelf.poster(&art.id).is_file());
        assert_eq!(fs::read_dir(shelf.dir.join(STAGING)).unwrap().count(), 0);
        let found = shelf.found(&art.id).unwrap();
        for master in [found.square.unwrap(), found.tall.unwrap()] {
            let spec = spec_of(&master, 1080).unwrap();
            let frames = (spec.meta.fps * 1.5) as usize;
            let player = super::super::player::Player::start(spec, || {});
            let started = std::time::Instant::now();
            let mut seen = 0;
            while seen < frames && started.elapsed() < Duration::from_secs(6) {
                seen += player.take().is_some() as usize;
                tokio::time::sleep(Duration::from_millis(3)).await;
            }
            assert_eq!(player.failed(), None);
            assert!(seen >= frames, "{master}: {seen} of {frames}");
        }
        shelf.remove(&art.id).unwrap();
        assert!(shelf.entries().is_empty());
        let _ = fs::remove_dir_all(&shelf.dir);
    }
}
