use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::Value;

use super::store::{Found, Store, write_atomic};
use super::{Offer, edition_free, is_edition_note, squash, words};

const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const WEB: &str = "https://music.apple.com";
const API: &str = "https://amp-api.music.apple.com/v1/catalog";
const STOREFRONT: &str = "us";
const TOKEN_MARGIN: u64 = 86_400;

pub struct Query<'a> {
    pub artists: &'a [String],
    pub album: &'a str,
    pub title: &'a str,
}

pub async fn find(client: &reqwest::Client, store: &Store, q: &Query<'_>) -> Result<Option<Found>> {
    let artist = q.artists.first().map(String::as_str).unwrap_or_default();
    let mut api = Session {
        client,
        store,
        token: token(client, store).await?,
        fresh: false,
    };
    let first = api.search(&format!("{} {}", artist, edition_free(q.album)), "albums,songs").await?;
    if let Some(found) = pick(&first.albums, q) {
        return Ok(Some(found));
    }
    if q.title.trim().is_empty() {
        return Ok(None);
    }
    let single = is_single(q, &first.albums);
    let mut songs = first.songs;
    let mut albums = first.albums;
    if !songs.iter().any(|s| song_matches(s, q, single)) {
        let performer = q.artists.iter().find(|a| squash(a) != "variousartists").map(String::as_str).unwrap_or(artist);
        songs.extend(api.search(&format!("{} {}", performer, q.title), "songs").await?.songs);
    }
    let mut owners: Vec<String> = Vec::new();
    for id in songs.iter().filter(|s| song_matches(s, q, single)).filter_map(|s| s.album_id.clone()) {
        if !owners.contains(&id) {
            owners.push(id);
        }
    }
    let mut homes: Vec<(String, String, bool)> = Vec::new();
    for id in owners.iter().take(4) {
        let owner = match albums.iter().find(|a| &a.id == id) {
            Some(a) => Some(a.clone()),
            None => api.album(id).await?,
        };
        if let Some(owner) = owner.filter(|a| !a.artist.trim().is_empty()) {
            if !albums.iter().any(|a| a.id == owner.id) {
                albums.push(owner.clone());
            }
            let home = (owner.name, owner.artist, owner.single);
            if !homes.iter().any(|h| squash(&edition_free(&h.0)) == squash(&edition_free(&home.0)) && squash(&h.1) == squash(&home.1)) {
                homes.push(home);
            }
        }
    }
    homes.sort_by_key(|h| h.2);
    let mut searched: Vec<String> = Vec::new();
    for (name, _, _) in homes.iter().take(2) {
        let freed = edition_free(name);
        let base = if squash(&freed) == squash(name) { stem(name).to_string() } else { freed };
        if searched.contains(&base) || albums.iter().any(|a| has_video(a) && strict_tier(&a.name, name).is_some()) {
            continue;
        }
        albums.extend(api.search(&base, "albums").await?.albums);
        searched.push(base);
    }
    Ok(homes.iter().find_map(|(name, credit, _)| pick_by(&albums, name, true, |a| squash(credit) == squash(&a.artist))))
}

pub async fn browse(client: &reqwest::Client, store: &Store, terms: &[String]) -> Result<Vec<Offer>> {
    let mut api = Session {
        client,
        store,
        token: token(client, store).await?,
        fresh: false,
    };
    let mut out: Vec<Offer> = Vec::new();
    for term in terms {
        let query = [("term", term.as_str()), ("types", "albums"), ("limit", "25"), ("extend", "editorialVideo"), ("platform", "web")];
        let body = api.get("search", &query).await?;
        for offer in offers(body.pointer("/results/albums/data")) {
            if !out.iter().any(|o| o.found.album_id == offer.found.album_id || (&o.found.square, &o.found.tall) == (&offer.found.square, &offer.found.tall)) {
                out.push(offer);
            }
        }
    }
    Ok(out)
}

pub async fn refresh(client: &reqwest::Client, store: &Store, album_id: &str) -> Result<Option<Found>> {
    let mut api = Session {
        client,
        store,
        token: token(client, store).await?,
        fresh: false,
    };
    Ok(api.album(album_id).await?.filter(has_video).map(|a| Found {
        album_id: a.id,
        square: a.square,
        tall: a.tall,
    }))
}

fn is_single(q: &Query<'_>, albums: &[Album]) -> bool {
    let note = words(q.album).iter().any(|w| w == "single" || w == "ep");
    let named_after_song = !q.title.trim().is_empty() && title_key(q.album) == title_key(q.title);
    let apple = albums.iter().any(|a| a.single && artist_matches(&a.artist, q.artists) && name_tier(&a.name, q.album).is_some());
    note || named_after_song || apple
}

struct Session<'a> {
    client: &'a reqwest::Client,
    store: &'a Store,
    token: String,
    fresh: bool,
}

impl Session<'_> {
    async fn get(&mut self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        loop {
            let res = self
                .client
                .get(format!("{API}/{STOREFRONT}/{path}"))
                .query(query)
                .bearer_auth(&self.token)
                .header("Origin", WEB)
                .header("User-Agent", BROWSER_UA)
                .send()
                .await?;
            if matches!(res.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                if self.fresh {
                    bail!("Apple Music refused the request");
                }
                self.token = token_refresh(self.client, self.store).await?;
                self.fresh = true;
                continue;
            }
            if res.status() == StatusCode::NOT_FOUND {
                return Ok(Value::Null);
            }
            return Ok(res.error_for_status()?.json().await.unwrap_or(Value::Null));
        }
    }

    async fn search(&mut self, term: &str, types: &str) -> Result<Results> {
        let body = self
            .get("search", &[("term", term), ("types", types), ("limit", "10"), ("extend", "editorialVideo"), ("platform", "web")])
            .await?;
        Ok(Results {
            albums: albums(body.pointer("/results/albums/data")),
            songs: songs(body.pointer("/results/songs/data")),
        })
    }

    async fn album(&mut self, id: &str) -> Result<Option<Album>> {
        let body = self.get(&format!("albums/{id}"), &[("extend", "editorialVideo"), ("platform", "web")]).await?;
        Ok(albums(body.get("data")).into_iter().next())
    }
}

struct Results {
    albums: Vec<Album>,
    songs: Vec<Song>,
}

#[derive(Debug, Clone, PartialEq)]
struct Album {
    id: String,
    name: String,
    artist: String,
    square: Option<String>,
    tall: Option<String>,
    single: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Song {
    name: String,
    artist: String,
    album: String,
    album_id: Option<String>,
}

fn albums(data: Option<&Value>) -> Vec<Album> {
    let Some(data) = data.and_then(Value::as_array) else { return Vec::new() };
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
                single: attrs.get("isSingle").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

fn offers(data: Option<&Value>) -> Vec<Offer> {
    let Some(items) = data.and_then(Value::as_array) else { return Vec::new() };
    albums(data)
        .into_iter()
        .filter(has_video)
        .map(|a| {
            let attrs = items.iter().find(|i| i.get("id").and_then(Value::as_str) == Some(a.id.as_str())).and_then(|i| i.get("attributes"));
            let text = |path: &str| attrs.and_then(|x| x.pointer(path)).and_then(Value::as_str);
            let frames = ["motionDetailSquare", "motionSquareVideo1x1", "motionDetailTall", "motionTallVideo3x4"];
            let poster = frames
                .iter()
                .find_map(|k| text(&format!("/editorialVideo/{k}/previewFrame/url")))
                .or_else(|| text("/artwork/url"))
                .filter(|u| u.starts_with("https://"));
            Offer {
                name: a.name,
                artist: a.artist,
                year: text("/releaseDate").and_then(|d| d.get(..4)).map(str::to_string),
                poster: poster.map(|u| u.replace("{w}x{h}", "480x480").replace("{c}", "bb").replace("{f}", "jpg")),
                found: Found {
                    album_id: a.id,
                    square: a.square,
                    tall: a.tall,
                },
            }
        })
        .collect()
}

fn songs(data: Option<&Value>) -> Vec<Song> {
    let Some(data) = data.and_then(Value::as_array) else { return Vec::new() };
    data.iter()
        .filter_map(|s| {
            let attrs = s.get("attributes")?;
            let text = |k: &str| attrs.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            Some(Song {
                name: attrs.get("name")?.as_str()?.to_string(),
                artist: text("artistName"),
                album: text("albumName"),
                album_id: attrs.get("url").and_then(Value::as_str).and_then(album_id_of),
            })
        })
        .collect()
}

fn album_id_of(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let after = &path[path.find("/album/")? + "/album/".len()..];
    let id = after.rsplit('/').next()?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then(|| id.to_string())
}

fn stem(title: &str) -> &str {
    let cut = [" (", " [", " - ", " – ", " — "].iter().filter_map(|m| title.find(m)).min().unwrap_or(title.len());
    if squash(&title[..cut]).is_empty() { title.trim() } else { title[..cut].trim() }
}

fn title_key(title: &str) -> String {
    squash(stem(title))
}

fn song_matches(song: &Song, q: &Query<'_>, any_album: bool) -> bool {
    !q.title.trim().is_empty()
        && title_key(&song.name) == title_key(q.title)
        && artist_matches(&song.artist, q.artists)
        && (any_album || name_tier(&song.album, q.album).is_some())
}

fn has_video(a: &Album) -> bool {
    a.square.is_some() || a.tall.is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    Loose,
    Edition,
    Base,
    Exact,
}

fn name_tier(found: &str, wanted: &str) -> Option<Tier> {
    strict_tier(found, wanted).filter(|t| *t != Tier::Loose)
}

fn strict_tier(found: &str, wanted: &str) -> Option<Tier> {
    let base = squash(&edition_free(wanted));
    let f = squash(found);
    if base.is_empty() {
        return None;
    }
    if f == squash(wanted) {
        return Some(Tier::Exact);
    }
    if f == base || squash(&edition_free(found)) == base {
        return Some(Tier::Base);
    }
    let fw = words(found);
    let bw = words(&edition_free(wanted));
    if fw.len() > bw.len() && fw[..bw.len()] == bw[..] && is_edition_note(&fw[bw.len()..].join(" ")) {
        return Some(Tier::Edition);
    }
    let live = |s: &str| words(s).iter().any(|w| w == "live");
    if title_key(found) == title_key(wanted) && !live(found) && !live(wanted) {
        return Some(Tier::Loose);
    }
    None
}

fn artist_matches(found: &str, wanted: &[String]) -> bool {
    let f = squash(found);
    !f.is_empty()
        && wanted.iter().map(|w| squash(w)).filter(|w| !w.is_empty()).any(|w| f == w || f.contains(&w) || w.contains(&f))
}

fn pick(albums: &[Album], q: &Query<'_>) -> Option<Found> {
    pick_by(albums, q.album, false, |a| artist_matches(&a.artist, q.artists))
}

fn pick_by(albums: &[Album], album: &str, loose: bool, credited: impl Fn(&Album) -> bool) -> Option<Found> {
    let tier = if loose { strict_tier } else { name_tier };
    albums
        .iter()
        .filter(|a| has_video(a))
        .filter(|a| credited(a))
        .filter_map(|a| tier(&a.name, album).map(|t| (t, a)))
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
            single: false,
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
        let q = |album| Query { artists: &artists, album, title: "" };
        assert_eq!(pick(&list, &q("Plastic Beach")).unwrap().album_id, "2");
        assert_eq!(pick(&list[..1], &q("Plastic Beach")).unwrap().album_id, "1");
        assert!(pick(&list, &q("Demon Days")).is_none());
        let strangers = vec!["Someone".to_string()];
        assert!(pick(&list, &Query { artists: &strangers, album: "Plastic Beach", title: "" }).is_none());
    }

    #[test]
    fn matches_compilations_through_the_song() {
        let artists = vec!["Travis Scott".to_string()];
        let q = Query {
            artists: &artists,
            album: "Grand Theft Auto VI: The Album (Deluxe Edition)",
            title: "Burn This Shit Down",
        };
        let song = |name: &str, artist: &str, album: &str, url: &str| Song {
            name: name.into(),
            artist: artist.into(),
            album: album.into(),
            album_id: album_id_of(url),
        };
        let on_deluxe = song("Burn This Shit Down", "Travis Scott", "Grand Theft Auto VI: The Album (Deluxe Edition)", "https://music.apple.com/us/album/gta/6837496123?i=6837497403");
        assert_eq!(on_deluxe.album_id.as_deref(), Some("6837496123"));
        assert!(song_matches(&on_deluxe, &q, false));
        assert!(!song_matches(&song("RHYNO", "Travis Scott", "Grand Theft Auto VI: The Album", ""), &q, false));
        assert!(!song_matches(&song("Burn This Shit Down", "Travis Scott", "UTOPIA", ""), &q, false));
        assert!(song_matches(&song("Burn This Shit Down (feat. Someone)", "Travis Scott", "Grand Theft Auto VI: The Album", ""), &q, false));
        assert!(song_matches(&song("Burn This Shit Down", "Travis Scott", "UTOPIA", ""), &q, true));
        let single_artists = vec!["Travis Scott".to_string(), "Grand Theft Auto VI".to_string()];
        let single = |album| Query {
            artists: &single_artists,
            album,
            title: "Burn This Shit Down (from GTAVI: The Album)",
        };
        assert!(is_single(&single("Burn This Shit Down (from GTAVI: The Album)"), &[]));
        assert!(is_single(&single("Burn This Shit Down - Single"), &[]));
        assert!(!is_single(&single("Grand Theft Auto VI: The Album"), &[]));
        let list = vec![
            album("6812476961", "Grand Theft Auto VI: The Album", "Various Artists", true),
            album("1", "Grand Theft Auto VI: The Album", "Someone Else", true),
            album("6837496123", "Grand Theft Auto VI: The Album (Deluxe Edition)", "Various Artists", false),
        ];
        assert!(pick(&list, &q).is_none());
        let credited = ["Various Artists".to_string()];
        let found = pick_by(&list, q.album, true, |a| credited.iter().any(|c| squash(c) == squash(&a.artist))).unwrap();
        assert_eq!(found.album_id, "6812476961");
    }

    #[test]
    fn ranks_album_names() {
        assert_eq!(name_tier("Ruby", "Ruby (The Complete Collection)"), Some(Tier::Base));
        assert_eq!(name_tier("Ruby (The Complete Collection)", "Ruby"), Some(Tier::Base));
        assert_eq!(name_tier("1989 (Taylor's Version)", "1989 (Taylor's Version)"), Some(Tier::Exact));
        assert_eq!(name_tier("1989", "1989 (Taylor's Version)"), Some(Tier::Base));
        assert_eq!(name_tier("Ruby (Midnight Bloom)", "Ruby"), None);
        assert_eq!(strict_tier("Ruby (Midnight Bloom)", "Ruby"), Some(Tier::Loose));
        assert_eq!(strict_tier("Ruby (Live in Seoul)", "Ruby"), None);
        assert_eq!(strict_tier("Ruby", "Ruby (Live)"), None);
        let list = vec![album("1", "1989", "Taylor Swift", true), album("2", "1989 (Taylor's Version)", "Taylor Swift", true)];
        let artists = vec!["Taylor Swift".to_string()];
        let q = |album| Query { artists: &artists, album, title: "" };
        assert_eq!(pick(&list, &q("1989 (Taylor's Version)")).unwrap().album_id, "2");
        assert_eq!(pick(&list, &q("1989")).unwrap().album_id, "1");
        let loose = vec![album("3", "Ruby", "JENNIE", true)];
        assert!(pick_by(&loose, "Ruby (Midnight Bloom)", false, |_| true).is_none());
        assert_eq!(pick_by(&loose, "Ruby (Midnight Bloom)", true, |_| true).unwrap().album_id, "3");
    }

    #[test]
    fn skips_albums_without_motion_artwork() {
        let list = vec![album("1", "Currents", "Tame Impala", false)];
        let artists = vec!["Tame Impala".to_string()];
        assert!(pick(&list, &Query { artists: &artists, album: "Currents", title: "" }).is_none());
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
        let list = albums(body.pointer("/results/albums/data"));
        assert_eq!(list[0].square.as_deref(), Some("sq.m3u8"));
        assert_eq!(list[0].tall.as_deref(), Some("tall.m3u8"));
        assert!(list[1].square.is_none());
    }

    #[test]
    fn offers_only_albums_that_move() {
        let body: Value = serde_json::json!([
            {"id": "9", "attributes": {"name": "A", "artistName": "B", "releaseDate": "2010-03-03", "artwork": {"url": "https://x/art/{w}x{h}bb.jpg"}, "editorialVideo": {
                "motionDetailTall": {"video": "tall.m3u8", "previewFrame": {"url": "https://x/tall/{w}x{h}bb.jpg"}},
                "motionDetailSquare": {"video": "sq.m3u8", "previewFrame": {"url": "https://x/sq/{w}x{h}bb.jpg"}}
            }}},
            {"id": "10", "attributes": {"name": "C", "artistName": "D", "artwork": {"url": "https://x/c/{w}x{h}bb.jpg"}}}
        ]);
        let list = offers(Some(&body));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].poster.as_deref(), Some("https://x/sq/480x480bb.jpg"));
        assert_eq!(list[0].year.as_deref(), Some("2010"));
        assert_eq!(list[0].found.tall.as_deref(), Some("tall.m3u8"));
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
