use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::Value;

use super::store::{Found, Store, write_atomic};
use super::{edition_free, is_edition_note, squash, words};

const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const WEB: &str = "https://music.apple.com";
const API: &str = "https://amp-api.music.apple.com/v1/catalog";
const STOREFRONT: &str = "us";
const TOKEN_MARGIN: u64 = 86_400;

pub struct Query<'a> {
    pub artists: &'a [String],
    pub album: &'a str,
}

pub async fn find(client: &reqwest::Client, store: &Store, q: &Query<'_>) -> Result<Option<Found>> {
    let artist = q.artists.first().map(String::as_str).unwrap_or_default();
    let term = format!("{} {}", artist, edition_free(q.album));
    let mut token = token(client, store).await?;
    let mut fresh = false;
    loop {
        match search(client, &token, &term).await {
            Ok(albums) => return Ok(pick(&albums, q)),
            Err(Denied) if !fresh => {
                token = token_refresh(client, store).await?;
                fresh = true;
            }
            Err(Denied) => bail!("Apple Music refused the request"),
        }
    }
}

struct Denied;

async fn search(client: &reqwest::Client, token: &str, term: &str) -> std::result::Result<Vec<Album>, Denied> {
    let url = format!("{API}/{STOREFRONT}/search");
    let res = client
        .get(url)
        .query(&[("term", term), ("types", "albums"), ("limit", "10"), ("extend", "editorialVideo"), ("platform", "web")])
        .bearer_auth(token)
        .header("Origin", WEB)
        .header("User-Agent", BROWSER_UA)
        .send()
        .await
        .map_err(|_| Denied)?;
    if matches!(res.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(Denied);
    }
    let body: Value = res.json().await.unwrap_or(Value::Null);
    Ok(albums(&body))
}

#[derive(Debug, Clone, PartialEq)]
struct Album {
    id: String,
    name: String,
    artist: String,
    square: Option<String>,
    tall: Option<String>,
}

fn albums(body: &Value) -> Vec<Album> {
    let Some(data) = body.pointer("/results/albums/data").and_then(Value::as_array) else { return Vec::new() };
    data.iter()
        .filter_map(|a| {
            let attrs = a.get("attributes")?;
            let video = |keys: [&str; 2]| {
                keys.iter()
                    .find_map(|k| attrs.pointer(&format!("/editorialVideo/{k}/video")).and_then(Value::as_str))
                    .map(str::to_string)
            };
            Some(Album {
                id: a.get("id")?.as_str()?.to_string(),
                name: attrs.get("name")?.as_str()?.to_string(),
                artist: attrs.get("artistName").and_then(Value::as_str).unwrap_or_default().to_string(),
                square: video(["motionDetailSquare", "motionSquareVideo1x1"]),
                tall: video(["motionDetailTall", "motionTallVideo3x4"]),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    Edition,
    Exact,
}

fn name_tier(found: &str, wanted: &str) -> Option<Tier> {
    let base = squash(&edition_free(wanted));
    let f = squash(found);
    if base.is_empty() {
        return None;
    }
    if f == squash(wanted) || f == base || squash(&edition_free(found)) == base {
        return Some(Tier::Exact);
    }
    let fw = words(found);
    let bw = words(&edition_free(wanted));
    if fw.len() > bw.len() && fw[..bw.len()] == bw[..] && is_edition_note(&fw[bw.len()..].join(" ")) {
        return Some(Tier::Edition);
    }
    None
}

fn artist_matches(found: &str, wanted: &[String]) -> bool {
    let f = squash(found);
    !f.is_empty()
        && wanted.iter().map(|w| squash(w)).filter(|w| !w.is_empty()).any(|w| f == w || f.contains(&w) || w.contains(&f))
}

fn pick(albums: &[Album], q: &Query<'_>) -> Option<Found> {
    albums
        .iter()
        .filter(|a| a.square.is_some() || a.tall.is_some())
        .filter(|a| artist_matches(&a.artist, q.artists))
        .filter_map(|a| name_tier(&a.name, q.album).map(|t| (t, a)))
        .max_by_key(|(t, a)| (*t, a.square.is_some() && a.tall.is_some()))
        .map(|(_, a)| Found {
            album_id: a.id.clone(),
            square: a.square.clone(),
            tall: a.tall.clone(),
        })
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn expiry(token: &str) -> Option<u64> {
    let payload = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    #[derive(Deserialize)]
    struct Claims {
        exp: u64,
    }
    serde_json::from_slice::<Claims>(&bytes).ok().map(|c| c.exp)
}

fn usable(token: &str) -> bool {
    expiry(token).is_some_and(|exp| exp > now() + TOKEN_MARGIN)
}

async fn token(client: &reqwest::Client, store: &Store) -> Result<String> {
    if let Ok(saved) = std::fs::read_to_string(store.token_path())
        && usable(saved.trim())
    {
        return Ok(saved.trim().to_string());
    }
    token_refresh(client, store).await
}

async fn token_refresh(client: &reqwest::Client, store: &Store) -> Result<String> {
    let page = get_text(client, &format!("{WEB}/{STOREFRONT}/browse")).await?;
    let scripts = script_paths(&page);
    if scripts.is_empty() {
        bail!("Apple Music's page had no scripts");
    }
    for path in scripts {
        let Ok(js) = get_text(client, &format!("{WEB}{path}")).await else { continue };
        if let Some(t) = find_jwt(&js) {
            write_atomic(&store.token_path(), t.as_bytes());
            return Ok(t);
        }
    }
    Err(anyhow!("no Apple Music web token found"))
}

async fn get_text(client: &reqwest::Client, url: &str) -> Result<String> {
    let res = client.get(url).header("User-Agent", BROWSER_UA).send().await.with_context(|| format!("fetching {url}"))?;
    if !res.status().is_success() {
        bail!("{url} answered {}", res.status());
    }
    Ok(res.text().await?)
}

fn script_paths(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find("/assets/") {
        let tail = &rest[at..];
        let end = tail.find(['"', '\'', ' ', '>']).unwrap_or(tail.len());
        let path = &tail[..end];
        if path.ends_with(".js") && !out.iter().any(|p| p == path) {
            out.push(path.to_string());
        }
        rest = &tail[end.max(1)..];
    }
    out.sort_by_key(|p| !p.contains("index"));
    out
}

fn find_jwt(js: &str) -> Option<String> {
    let token_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '=' | '.');
    let mut rest = js;
    while let Some(at) = rest.find("eyJ") {
        let tail = &rest[at..];
        let end = tail.find(|c: char| !token_char(c)).unwrap_or(tail.len());
        let candidate = &tail[..end];
        let quoted = at > 0 && matches!(rest.as_bytes()[at - 1], b'"' | b'\'');
        if quoted && candidate.split('.').filter(|p| !p.is_empty()).count() == 3 && expiry(candidate).is_some() {
            return Some(candidate.to_string());
        }
        rest = &tail[3..];
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(id: &str, name: &str, artist: &str, video: bool) -> Album {
        Album {
            id: id.into(),
            name: name.into(),
            artist: artist.into(),
            square: video.then(|| format!("{id}-square")),
            tall: video.then(|| format!("{id}-tall")),
        }
    }

    #[test]
    fn picks_the_exact_album_over_editions_and_strangers() {
        let list = vec![
            album("1", "Plastic Beach (Deluxe Version)", "Gorillaz", true),
            album("2", "Plastic Beach", "Gorillaz", true),
            album("3", "Plastic Beach - Single", "Neon Beast", true),
        ];
        let artists = vec!["Gorillaz".to_string()];
        let q = |album| Query { artists: &artists, album };
        assert_eq!(pick(&list, &q("Plastic Beach")).unwrap().album_id, "2");
        assert_eq!(pick(&list[..1], &q("Plastic Beach")).unwrap().album_id, "1");
        assert!(pick(&list, &q("Demon Days")).is_none());
        let strangers = vec!["Someone".to_string()];
        assert!(pick(&list, &Query { artists: &strangers, album: "Plastic Beach" }).is_none());
    }

    #[test]
    fn skips_albums_without_motion_artwork() {
        let list = vec![album("1", "Currents", "Tame Impala", false)];
        let artists = vec!["Tame Impala".to_string()];
        assert!(pick(&list, &Query { artists: &artists, album: "Currents" }).is_none());
    }

    #[test]
    fn reads_motion_videos_from_search_results() {
        let body: Value = serde_json::json!({"results": {"albums": {"data": [
            {"id": "9", "attributes": {"name": "A", "artistName": "B", "editorialVideo": {
                "motionSquareVideo1x1": {"video": "sq.m3u8"},
                "motionDetailTall": {"video": "tall.m3u8"}
            }}},
            {"id": "10", "attributes": {"name": "C", "artistName": "D"}}
        ]}}});
        let list = albums(&body);
        assert_eq!(list[0].square.as_deref(), Some("sq.m3u8"));
        assert_eq!(list[0].tall.as_deref(), Some("tall.m3u8"));
        assert!(list[1].square.is_none());
    }

    #[test]
    fn finds_tokens_and_their_expiry() {
        let claims = URL_SAFE_NO_PAD.encode(br#"{"iss":"x","exp":4102444800}"#);
        let jwt = format!("eyJhbGciOiJFUzI1NiJ9.{claims}.c2ln");
        let js = format!(r#"var a="eyJnotatoken";const t="{jwt}";"#);
        assert_eq!(find_jwt(&js).as_deref(), Some(jwt.as_str()));
        assert!(usable(&jwt));
        assert_eq!(script_paths(r#"<script src="/assets/vendor~a.js"></script><script src="/assets/index~b.js">"#)[0], "/assets/index~b.js");
    }
}
