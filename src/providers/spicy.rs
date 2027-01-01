use futures::future::{BoxFuture, join_all};
use serde::Deserialize;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{Candidate, LyricsProvider, ProviderError, ProviderResult, RateGate, TrackQuery, gate_for, retry_after, spicy_sdk};
use crate::config::MatchTier;
use crate::lyrics::{Contributor, Credits, LyricLine, Lyrics, Syllable, SyncKind, VocalGroup};

pub const ID: &str = "spicy-lyrics";
pub const NAME: &str = "Spicy Lyrics";
const BASE: &str = "https://api.spicylyrics.org";

static SDK_ONLY: AtomicBool = AtomicBool::new(false);
const FORCE_SDK_ENV: &str = "RHYLO_SPICY_SDK";

pub struct SpicyLyrics {
    client: reqwest::Client,
    key: String,
    min_tier: MatchTier,
    check_results: Option<usize>,
    checked: Mutex<HashMap<String, Lyrics>>,
    gate: Arc<RateGate>,
}

impl SpicyLyrics {
    pub fn new(client: reqwest::Client, key: String, min_tier: MatchTier, check_results: Option<usize>) -> Self {
        Self {
            client,
            key,
            min_tier,
            check_results,
            checked: Mutex::new(HashMap::new()),
            gate: gate_for(ID, Duration::from_millis(250)),
        }
    }

    fn checked(&self) -> std::sync::MutexGuard<'_, HashMap<String, Lyrics>> {
        self.checked.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn request(&self, req: Request<'_>) -> ProviderResult<serde_json::Value> {
        self.gate.acquire().await?;
        let result = self.dispatch(req).await;
        self.gate.observe(result).await
    }

    async fn dispatch(&self, req: Request<'_>) -> ProviderResult<serde_json::Value> {
        let secret = is_secret_key(&self.key);
        if !secret && (SDK_ONLY.load(Ordering::Relaxed) || std::env::var_os(FORCE_SDK_ENV).is_some_and(|v| v == "1")) {
            return self.via_sdk(req).await;
        }
        match self.via_v1(req).await? {
            V1::Body(body) => Ok(body),
            V1::SdkOnly(_) if !secret => {
                SDK_ONLY.store(true, Ordering::Relaxed);
                self.via_sdk(req).await
            }
            V1::SdkOnly(message) => Err(ProviderError::NotConfigured(message)),
        }
    }

    async fn via_sdk(&self, req: Request<'_>) -> ProviderResult<serde_json::Value> {
        let bridge = spicy_sdk::for_key(&self.key)?;
        match req {
            Request::Lyrics(id) => bridge.get_lyrics(id).await,
            Request::Search(q) => bridge.search(search_arg(q)).await,
        }
    }

    async fn via_v1(&self, req: Request<'_>) -> ProviderResult<V1> {
        let (url, query) = match req {
            Request::Lyrics(id) => (format!("{BASE}/v1/lyrics/{}", urlencode_path(id)), Vec::new()),
            Request::Search(q) => (format!("{BASE}/v1/tracks/search"), search_query(q)),
        };
        let resp = self
            .client
            .get(&url)
            .bearer_auth(&self.key)
            .query(&query)
            .send()
            .await?;
        let status = resp.status().as_u16();
        if status == 200 {
            let mut json = resp.json::<serde_json::Value>().await?;
            return match json.get_mut("Body").map(serde_json::Value::take) {
                Some(body) => Ok(V1::Body(body)),
                None => Err(ProviderError::Parse("missing Body".into())),
            };
        }
        let retry = retry_after(&resp);
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        v1_error(
            status,
            body["Body"]["error"].as_str().unwrap_or(""),
            body["Body"]["message"].as_str().unwrap_or(""),
            retry,
        )
    }

    async fn lyrics_by_id(&self, id: &str) -> ProviderResult<Lyrics> {
        let body = self.request(Request::Lyrics(id)).await?;
        let parsed: Body = serde_json::from_value(body).map_err(|e| ProviderError::Parse(e.to_string()))?;
        convert(parsed)
    }

    async fn search_results(&self, q: &TrackQuery) -> ProviderResult<Vec<SearchResult>> {
        let mut body = self.request(Request::Search(q)).await?;
        let results = body["results"].take();
        serde_json::from_value(results).map_err(|e| ProviderError::Parse(e.to_string()))
    }

    async fn keep_available(&self, candidates: Vec<Candidate>) -> ProviderResult<Vec<Candidate>> {
        let probes = join_all(candidates.iter().map(|c| self.lyrics_by_id(&c.id))).await;
        let mut kept = Vec::new();
        let mut found = HashMap::new();
        let mut failure = None;
        for (mut c, probe) in candidates.into_iter().zip(probes) {
            match probe {
                Ok(lyrics) => {
                    c.kind_hint = Some(lyrics.kind);
                    found.insert(c.id.clone(), lyrics);
                    kept.push(c);
                }
                Err(ProviderError::NotFound) => {}
                Err(e) => {
                    failure.get_or_insert(e);
                }
            }
        }
        *self.checked() = found;
        match failure {
            Some(e) if kept.is_empty() => Err(e),
            _ => Ok(kept),
        }
    }

    fn candidate(&self, r: &SearchResult, id: &str, album: Option<String>, duration: f64, note: Option<String>) -> Candidate {
        Candidate {
            provider: ID.into(),
            id: id.to_string(),
            title: r.title.clone(),
            artists: r.artists.clone(),
            album,
            duration: Some(duration),
            tier: parse_tier(&r.tier),
            kind_hint: None,
            note,
        }
    }
}

#[derive(Clone, Copy)]
enum Request<'a> {
    Lyrics(&'a str),
    Search(&'a TrackQuery),
}

#[derive(Debug)]
enum V1 {
    Body(serde_json::Value),
    SdkOnly(String),
}

fn is_secret_key(key: &str) -> bool {
    key.starts_with("sl_sk_")
}

fn v1_error(status: u16, code: &str, message: &str, retry: Option<u64>) -> ProviderResult<V1> {
    let text = if message.is_empty() { code.to_string() } else { message.to_string() };
    Err(match (status, code) {
        (403, "sdk_only") => return Ok(V1::SdkOnly(text)),
        (_, "approved_only") => ProviderError::NotConfigured(if message.is_empty() {
            "Spicy Lyrics only accepts approved apps' keys now".into()
        } else {
            text
        }),
        (404, _) => ProviderError::NotFound,
        (429, _) => ProviderError::RateLimited(retry),
        (503, _) => ProviderError::Unavailable(text, retry),
        (401 | 403, _) => ProviderError::NotConfigured(text),
        _ => ProviderError::Http(status, text),
    })
}

fn search_query(q: &TrackQuery) -> Vec<(&'static str, String)> {
    let mut query: Vec<(&str, String)> = vec![("title", q.title.clone()), ("limit", "10".into())];
    if !q.artists.is_empty() {
        query.push(("artist", q.artist_line()));
    }
    if let Some(album) = q.album.as_ref().filter(|a| !a.is_empty()) {
        query.push(("album", album.clone()));
    }
    if let Some(d) = q.duration {
        query.push(("duration", format!("{d:.3}")));
    }
    query
}

fn search_arg(q: &TrackQuery) -> serde_json::Value {
    let mut arg = serde_json::Map::new();
    arg.insert("title".into(), q.title.clone().into());
    if !q.artists.is_empty() {
        arg.insert("artist".into(), q.artist_line().into());
    }
    if let Some(album) = q.album.as_ref().filter(|a| !a.is_empty()) {
        arg.insert("album".into(), album.clone().into());
    }
    if let Some(d) = q.duration.filter(|d| d.is_finite()) {
        arg.insert("duration".into(), ((d * 1000.0).round() / 1000.0).into());
    }
    arg.insert("limit".into(), 10.into());
    serde_json::Value::Object(arg)
}

fn urlencode_path(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}

fn parse_tier(t: &str) -> Option<MatchTier> {
    Some(match t {
        "exact" => MatchTier::Exact,
        "likely" => MatchTier::Likely,
        "version" => MatchTier::Version,
        "other_artist" => MatchTier::OtherArtist,
        "related" => MatchTier::Related,
        _ => return None,
    })
}

impl LyricsProvider for SpicyLyrics {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn ready(&self) -> Result<(), String> {
        Ok(())
    }

    fn lookup<'a>(&'a self, q: &'a TrackQuery) -> BoxFuture<'a, ProviderResult<Option<(Candidate, Lyrics)>>> {
        Box::pin(async move {
            let direct = q.spotify_id.clone().or_else(|| q.isrc.clone());
            if let Some(id) = direct {
                return match self.lyrics_by_id(&id).await {
                    Ok(lyrics) => Ok(Some((
                        Candidate {
                            provider: ID.into(),
                            id,
                            title: q.title.clone(),
                            artists: q.artists.clone(),
                            album: q.album.clone(),
                            duration: q.duration,
                            tier: Some(MatchTier::Exact),
                            kind_hint: Some(lyrics.kind),
                            note: Some("matched by track id".into()),
                        },
                        lyrics,
                    ))),
                    Err(ProviderError::NotFound) => Ok(None),
                    Err(e) => Err(e),
                };
            }
            if !q.is_searchable() {
                return Ok(None);
            }
            let results = self.search_results(q).await?;
            let Some(best) = results.first() else { return Ok(None) };
            let tier = parse_tier(&best.tier).unwrap_or(MatchTier::Related);
            if tier > self.min_tier {
                return Ok(None);
            }
            match self.lyrics_by_id(&best.id).await {
                Ok(lyrics) => {
                    let mut c = self.candidate(best, &best.id, best.album.clone(), best.duration, None);
                    c.kind_hint = Some(lyrics.kind);
                    Ok(Some((c, lyrics)))
                }
                Err(ProviderError::NotFound) => Ok(None),
                Err(e) => Err(e),
            }
        })
    }

    fn search<'a>(&'a self, q: &'a TrackQuery) -> BoxFuture<'a, ProviderResult<Vec<Candidate>>> {
        Box::pin(async move {
            let mut out = Vec::new();
            if let Some(id) = &q.spotify_id {
                out.push(Candidate {
                    provider: ID.into(),
                    id: id.clone(),
                    title: q.title.clone(),
                    artists: q.artists.clone(),
                    album: q.album.clone(),
                    duration: q.duration,
                    tier: Some(MatchTier::Exact),
                    kind_hint: None,
                    note: Some("playing track".into()),
                });
            }
            if q.is_searchable() {
                for r in self.search_results(q).await? {
                    if !out.iter().any(|c| c.id == r.id) {
                        out.push(self.candidate(&r, &r.id, r.album.clone(), r.duration, None));
                    }
                    for v in &r.variants {
                        if !out.iter().any(|c| c.id == v.id) {
                            out.push(self.candidate(
                                &r,
                                &v.id,
                                v.album.clone(),
                                v.duration,
                                Some("other release".into()),
                            ));
                        }
                    }
                }
            }
            let Some(limit) = self.check_results else {
                return Ok(out);
            };
            out.truncate(limit.max(1));
            self.keep_available(out).await
        })
    }

    fn forget_retained(&self) {
        self.checked().clear();
    }

    fn fetch<'a>(&'a self, c: &'a Candidate) -> BoxFuture<'a, ProviderResult<Lyrics>> {
        Box::pin(async move {
            let checked = self.checked().remove(&c.id);
            match checked {
                Some(lyrics) => Ok(lyrics),
                None => self.lyrics_by_id(&c.id).await,
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct SearchResult {
    id: String,
    title: String,
    #[serde(default)]
    artists: Vec<String>,
    album: Option<String>,
    duration: f64,
    tier: String,
    #[serde(default)]
    variants: Vec<Variant>,
}

#[derive(Debug, Deserialize)]
struct Variant {
    id: String,
    album: Option<String>,
    duration: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Body {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(default)]
    content: Option<serde_json::Value>,
    #[serde(default)]
    lines: Option<Vec<StaticLine>>,
    #[serde(default)]
    song_writers: Vec<String>,
    #[serde(default)]
    upload_attribution: Option<Attribution>,
    #[serde(rename = "source", default)]
    source: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Attribution {
    uploader: Option<Person>,
    maker: Option<Person>,
}

#[derive(Debug, Deserialize)]
struct Person {
    username: String,
    url: Option<String>,
    #[serde(default)]
    id: Option<serde_json::Value>,
    #[serde(default)]
    avatar: Option<String>,
}

impl Person {
    fn profile(&self) -> Option<String> {
        if let Some(url) = self.url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
            return Some(url.to_string());
        }
        let id = match self.id.as_ref()? {
            serde_json::Value::String(s) => s.trim().to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => return None,
        };
        let safe = !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        safe.then(|| format!("https://spicylyrics.org/uid/{id}"))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StaticLine {
    text: String,
    transliterated_text: Option<String>,
    translated_text: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LineLine {
    #[serde(rename = "Type", default)]
    kind: Option<String>,
    text: String,
    start_time: f64,
    end_time: f64,
    #[serde(default)]
    opposite_aligned: bool,
    transliterated_text: Option<String>,
    translated_text: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SylLine {
    #[serde(rename = "Type", default)]
    kind: Option<String>,
    #[serde(default)]
    opposite_aligned: bool,
    #[serde(default)]
    lead: Group,
    #[serde(default)]
    background: Vec<Group>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Group {
    #[serde(default)]
    syllables: Vec<Syl>,
    start_time: Option<f64>,
    end_time: Option<f64>,
    transliterated_text: Option<String>,
    translated_text: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Syl {
    text: String,
    start_time: Option<f64>,
    end_time: Option<f64>,
    #[serde(default)]
    is_part_of_word: bool,
    transliterated_text: Option<String>,
    #[serde(default)]
    transliterated_is_part_of_word: bool,
}

fn source_label(source: Option<&str>) -> String {
    match source {
        Some("spicy_lyrics") => "Community sync".into(),
        Some("apple_music") => "Apple Music".into(),
        Some("spotify") => "Spotify".into(),
        _ => "Unknown source".into(),
    }
}

fn source_tag(source: Option<&str>) -> Option<String> {
    match source {
        Some("spicy_lyrics") => Some("Community".into()),
        Some("apple_music") => Some("Apple Music".into()),
        Some("spotify") => Some("Spotify".into()),
        _ => None,
    }
}

fn convert_group(g: Group) -> VocalGroup {
    let syllables: Vec<Syllable> = g
        .syllables
        .into_iter()
        .map(|s| {
            let start = s.start_time.unwrap_or(0.0);
            Syllable {
                text: s.text,
                start,
                end: s.end_time.unwrap_or(start),
                part_of_word: s.is_part_of_word,
                roman: s.transliterated_text,
                roman_part_of_word: s.transliterated_is_part_of_word,
            }
        })
        .collect();
    let start = g
        .start_time
        .or_else(|| syllables.first().map(|s| s.start))
        .unwrap_or(0.0);
    let end = g
        .end_time
        .or_else(|| syllables.last().map(|s| s.end))
        .unwrap_or(start);
    VocalGroup {
        start,
        end,
        syllables,
        roman: g.transliterated_text,
        translation: g.translated_text,
    }
}

fn convert(body: Body) -> ProviderResult<Lyrics> {
    let mut contributors = Vec::new();
    if body.source.as_deref() == Some("spicy_lyrics")
        && let Some(attr) = body.upload_attribution
    {
        for (role, person) in [("Synced by", attr.maker), ("Uploaded by", attr.uploader)] {
            if let Some(p) = person {
                contributors.push(Contributor {
                    role: role.into(),
                    url: p.profile(),
                    avatar: p.avatar.filter(|a| !a.trim().is_empty()),
                    name: p.username,
                });
            }
        }
    }
    let credits = Credits {
        provider: NAME.into(),
        provider_url: Some("https://spicylyrics.org".into()),
        provider_credit: None,
        source: Some(source_label(body.source.as_deref())),
        source_tag: source_tag(body.source.as_deref()),
        songwriters: body.song_writers,
        contributors,
    };
    let parse_err = |e: serde_json::Error| ProviderError::Parse(e.to_string());
    let (kind, lines) = match body.kind.as_str() {
        "Syllable" => {
            let raw: Vec<SylLine> =
                serde_json::from_value(body.content.unwrap_or_default()).map_err(parse_err)?;
            let lines = raw
                .into_iter()
                .filter(|l| l.kind.as_deref().is_none_or(|k| k == "Vocal"))
                .map(|l| {
                    let lead = convert_group(l.lead);
                    let background: Vec<VocalGroup> = l.background.into_iter().map(convert_group).collect();
                    LyricLine {
                        start: lead.start,
                        end: lead.end,
                        opposite: l.opposite_aligned,
                        lead,
                        background,
                        background_only: false,
                    }
                })
                .collect();
            (SyncKind::Syllable, lines)
        }
        "Line" => {
            let raw: Vec<LineLine> =
                serde_json::from_value(body.content.unwrap_or_default()).map_err(parse_err)?;
            let lines = raw
                .into_iter()
                .filter(|l| l.kind.as_deref().is_none_or(|k| k == "Vocal"))
                .map(|l| {
                    let mut lead = VocalGroup::single(l.text, l.start_time, l.end_time);
                    lead.roman = l.transliterated_text;
                    lead.translation = l.translated_text;
                    LyricLine {
                        start: l.start_time,
                        end: l.end_time,
                        opposite: l.opposite_aligned,
                        lead,
                        background: Vec::new(),
                        background_only: false,
                    }
                })
                .collect();
            (SyncKind::Line, lines)
        }
        "Static" => {
            let lines = body
                .lines
                .unwrap_or_default()
                .into_iter()
                .map(|l| {
                    let mut lead = VocalGroup::single(l.text, 0.0, 0.0);
                    lead.roman = l.transliterated_text;
                    lead.translation = l.translated_text;
                    LyricLine {
                        start: 0.0,
                        end: 0.0,
                        opposite: false,
                        lead,
                        background: Vec::new(),
                        background_only: false,
                    }
                })
                .collect();
            (SyncKind::Static, lines)
        }
        other => return Err(ProviderError::Parse(format!("unknown lyrics type {other}"))),
    };
    let mut lyrics = Lyrics {
        kind,
        lines,
        credits,
        language: None,
        instrumental: false,
    };
    lyrics.sort();
    if lyrics.is_empty() {
        return Err(ProviderError::NotFound);
    }
    Ok(lyrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fetch_reuses_checked_lyrics_once() {
        let p = SpicyLyrics::new(reqwest::Client::new(), String::new(), MatchTier::Exact, Some(5));
        let body: Body = serde_json::from_value(serde_json::json!({"Type": "Static", "Lines": [{"Text": "a"}], "source": "spotify"})).unwrap();
        p.checked().insert("x".into(), convert(body).unwrap());
        let c = Candidate {
            provider: ID.into(),
            id: "x".into(),
            title: "t".into(),
            artists: vec![],
            album: None,
            duration: None,
            tier: None,
            kind_hint: None,
            note: None,
        };
        let l = p.fetch(&c).await.unwrap();
        assert_eq!(l.lines[0].lead.text(), "a");
        assert!(p.checked().is_empty());
    }

    #[test]
    fn classifies_v1_refusals() {
        assert!(matches!(v1_error(403, "sdk_only", "", None), Ok(V1::SdkOnly(m)) if m == "sdk_only"));
        assert!(matches!(v1_error(403, "approved_only", "", None), Err(ProviderError::NotConfigured(m)) if m.contains("approved")));
        assert!(matches!(v1_error(403, "key_revoked", "revoked", None), Err(ProviderError::NotConfigured(m)) if m == "revoked"));
        assert!(matches!(v1_error(401, "sdk_only", "", None), Err(ProviderError::NotConfigured(_))));
        assert!(matches!(v1_error(404, "lyrics_not_found", "", None), Err(ProviderError::NotFound)));
        assert!(matches!(v1_error(429, "rate_limited", "", Some(4)), Err(ProviderError::RateLimited(Some(4)))));
        assert!(matches!(v1_error(503, "server_busy", "", Some(2)), Err(ProviderError::Unavailable(m, Some(2))) if m == "server_busy"));
        assert!(matches!(v1_error(500, "x", "boom", None), Err(ProviderError::Http(500, m)) if m == "boom"));
    }

    #[test]
    fn routes_keys_by_kind() {
        assert!(is_secret_key("sl_sk_abc"));
        assert!(!is_secret_key("sl_pk_abc"));
        assert!(!is_secret_key(crate::config::SPICY_PUBLIC_KEY));
    }

    #[test]
    fn builds_search_arguments_like_v1() {
        let q = TrackQuery {
            title: "Call Back".into(),
            artists: vec!["Don Toliver".into(), "Someone".into()],
            album: Some(String::new()),
            duration: Some(123.84049),
            ..Default::default()
        };
        let arg = search_arg(&q);
        assert_eq!(arg, serde_json::json!({"title": "Call Back", "artist": "Don Toliver, Someone", "duration": 123.84, "limit": 10}));
        let query = search_query(&q);
        assert!(query.contains(&("duration", "123.840".into())));
        assert!(!query.iter().any(|(k, _)| *k == "album"));
        let bare = search_arg(&TrackQuery { title: "x".into(), album: Some("A".into()), ..Default::default() });
        assert_eq!(bare, serde_json::json!({"title": "x", "album": "A", "limit": 10}));
    }

    #[test]
    fn converts_syllable_body() {
        let json = serde_json::json!({
            "Type": "Syllable",
            "SongWriters": ["A"],
            "Content": [{
                "Type": "Vocal",
                "OppositeAligned": true,
                "Lead": {
                    "Syllables": [
                        {"Text": "he", "StartTime": 1.0, "EndTime": 1.2, "IsPartOfWord": true},
                        {"Text": "llo", "StartTime": 1.2, "EndTime": 1.5, "IsPartOfWord": false}
                    ],
                    "StartTime": 1.0, "EndTime": 1.5
                },
                "Background": [{"Syllables": [{"Text": "oh", "StartTime": 1.6, "EndTime": 2.0}]}]
            }],
            "id": "x", "ids": {"spotify": "x"},
            "UploadAttribution": {"Uploader": {"id": "1", "username": "u", "url": "https://x/u"}},
            "source": "spicy_lyrics"
        });
        let body: Body = serde_json::from_value(json).unwrap();
        let l = convert(body).unwrap();
        assert_eq!(l.kind, SyncKind::Syllable);
        assert!(l.lines[0].opposite);
        assert_eq!(l.lines[0].lead.text(), "hello");
        assert_eq!(l.lines[0].background.len(), 1);
        assert_eq!(l.credits.contributors.len(), 1);
        assert_eq!(l.credits.contributors[0].role, "Uploaded by");
    }

    #[test]
    fn keeps_avatars_and_links_profiles_by_id() {
        let json = serde_json::json!({
            "Type": "Static",
            "Lines": [{"Text": "hello"}],
            "UploadAttribution": {
                "Maker": {"id": 42, "username": "ana", "avatar": "https://cdn.example/ana.png"},
                "Uploader": {"id": "u-1", "username": "bo", "url": "https://x/bo"}
            },
            "source": "spicy_lyrics"
        });
        let body: Body = serde_json::from_value(json).unwrap();
        let people = convert(body).unwrap().credits.contributors;
        assert_eq!(people[0].url.as_deref(), Some("https://spicylyrics.org/uid/42"));
        assert_eq!(people[0].avatar.as_deref(), Some("https://cdn.example/ana.png"));
        assert_eq!(people[1].url.as_deref(), Some("https://x/bo"));
        assert_eq!(people[1].avatar, None);
    }

    #[test]
    fn keeps_background_only_and_early_background_lines() {
        let json = serde_json::json!({
            "Type": "Syllable",
            "Content": [
                {
                    "Type": "Vocal",
                    "OppositeAligned": true,
                    "Lead": {"Syllables": []},
                    "Background": [{"Syllables": [{"Text": "(ooh)", "StartTime": 0.5, "EndTime": 1.5}]}]
                },
                {
                    "Type": "Vocal",
                    "Lead": {"Syllables": [{"Text": "go", "StartTime": 3.0, "EndTime": 3.5}], "StartTime": 3.0, "EndTime": 3.5},
                    "Background": [{"Syllables": [{"Text": "(hey)", "StartTime": 2.2, "EndTime": 2.8}]}]
                }
            ],
            "id": "x", "ids": {"spotify": "x"}, "source": "spotify"
        });
        let body: Body = serde_json::from_value(json).unwrap();
        let l = convert(body).unwrap();
        assert_eq!(l.lines.len(), 2);
        let first = &l.lines[0];
        assert!(first.background_only && first.opposite);
        assert_eq!(first.lead.text(), "(ooh)");
        assert!((first.start - 0.5).abs() < 1e-9);
        assert!((l.lines[1].start - 2.2).abs() < 1e-9);
        assert!(!l.lines[1].background_only);
    }

    #[test]
    fn a_lead_end_that_covers_the_background_is_not_the_end_of_the_primary_vocals() {
        let json = serde_json::json!({
            "Type": "Syllable",
            "Content": [{
                "Type": "Vocal",
                "Lead": {"Syllables": [{"Text": "go", "StartTime": 31.0, "EndTime": 33.5}], "StartTime": 31.0, "EndTime": 35.3},
                "Background": [{"Syllables": [{"Text": "(hey)", "StartTime": 31.9, "EndTime": 35.3}], "StartTime": 31.9, "EndTime": 35.3}]
            }],
            "id": "x", "ids": {"spotify": "x"}, "source": "spicy_lyrics"
        });
        let body: Body = serde_json::from_value(json).unwrap();
        let l = convert(body).unwrap();
        assert_eq!((l.lines[0].primary_end(), l.lines[0].full_end()), (33.5, 35.3));
    }

    #[test]
    fn omits_attribution_for_commercial_sources() {
        let json = serde_json::json!({
            "Type": "Static", "Lines": [{"Text": "a"}], "id": "x", "ids": {"spotify": "x"},
            "source": "spotify"
        });
        let body: Body = serde_json::from_value(json).unwrap();
        let l = convert(body).unwrap();
        assert!(l.credits.contributors.is_empty());
        assert_eq!(l.credits.source.as_deref(), Some("Spotify"));
        assert_eq!(l.credits.source_tag.as_deref(), Some("Spotify"));
    }

    #[test]
    fn labels_unknown_source() {
        let json = serde_json::json!({"Type": "Static", "Lines": [{"Text": "a"}], "id": "x", "ids": {"spotify": "x"}, "source": "unknown"});
        let body: Body = serde_json::from_value(json).unwrap();
        let l = convert(body).unwrap();
        assert_eq!(l.credits.source.as_deref(), Some("Unknown source"));
        assert_eq!(l.credits.source_tag, None);
    }
}
