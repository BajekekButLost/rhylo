use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures::future::BoxFuture;

use crate::config::{Config, MatchTier};
use crate::lyrics::{Contributor, Credits, Lyrics};
use crate::providers::{Candidate, KNOWN_PROVIDERS, LyricsProvider, ProviderError, ProviderResult, Registry, TrackQuery, local, lrclib, lrcmux, lrcred, ordered_ids, provider_name, spicy, unison};

const QUICK: Duration = Duration::from_millis(60);

#[derive(Debug, Clone)]
pub enum Reply {
    Lyrics,
    Nothing,
    Fail(ProviderError),
}

#[derive(Debug, Clone)]
pub struct Answer {
    pub reply: Reply,
    pub delay: Duration,
}

impl Answer {
    pub fn quick(reply: Reply) -> Self {
        Self { reply, delay: QUICK }
    }

    pub fn slow(reply: Reply, delay: Duration) -> Self {
        Self { reply, delay }
    }
}

#[derive(Debug, Default)]
pub struct Plan {
    lyrics: Option<Lyrics>,
    answers: HashMap<&'static str, Answer>,
}

#[derive(Debug, Clone, Default)]
pub struct Plans(Arc<Mutex<Plan>>);

impl Plans {
    fn lock(&self) -> MutexGuard<'_, Plan> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn sing(&self, lyrics: Option<Lyrics>) {
        self.lock().lyrics = lyrics;
    }

    pub fn reset(&self) -> bool {
        !std::mem::take(&mut self.lock().answers).is_empty()
    }

    pub fn answer(&self, id: &'static str, answer: Answer) {
        self.lock().answers.insert(id, answer);
    }

    pub fn answer_all(&self, answer: &Answer) {
        for p in KNOWN_PROVIDERS {
            self.answer(p.id, answer.clone());
        }
    }

    pub fn only(&self, id: &'static str) {
        self.answer_all(&Answer::quick(Reply::Nothing));
        self.answer(id, Answer::quick(Reply::Lyrics));
    }

    fn of(&self, id: &'static str) -> Answer {
        let usual = if id == local::ID { Reply::Nothing } else { Reply::Lyrics };
        self.lock().answers.get(id).cloned().unwrap_or(Answer::quick(usual))
    }

    fn lyrics(&self, id: &str) -> Option<Lyrics> {
        let mut lyrics = self.lock().lyrics.clone()?;
        lyrics.credits = credits(id);
        Some(lyrics)
    }

    pub fn registry(&self, cfg: &Config) -> Registry {
        let providers = ordered_ids(cfg)
            .iter()
            .filter(|id| cfg.providers.is_enabled(id))
            .filter_map(|id| KNOWN_PROVIDERS.iter().find(|p| p.id == id.as_str()))
            .map(|p| Arc::new(Pretender { id: p.id, plans: self.clone() }) as Arc<dyn LyricsProvider>)
            .collect();
        Registry {
            providers,
            prefer_synced: cfg.providers.prefer_synced,
            prioritize_local: cfg.providers.local_library.prioritize,
        }
    }
}

struct Pretender {
    id: &'static str,
    plans: Plans,
}

impl Pretender {
    async fn answer(&self) -> ProviderResult<Option<Lyrics>> {
        let answer = self.plans.of(self.id);
        tokio::time::sleep(answer.delay).await;
        match answer.reply {
            Reply::Lyrics => Ok(self.plans.lyrics(self.id)),
            Reply::Nothing => Ok(None),
            Reply::Fail(e) => Err(e),
        }
    }

    fn candidate(&self, q: &TrackQuery, tier: MatchTier) -> Candidate {
        let note = match tier {
            MatchTier::Exact | MatchTier::Likely => None,
            _ => Some("test result".to_string()),
        };
        Candidate {
            provider: self.id.to_string(),
            id: format!("test-{tier:?}"),
            title: if tier == MatchTier::Version { format!("{} (Live)", q.title) } else { q.title.clone() },
            artists: if tier == MatchTier::OtherArtist { vec!["Another Artist".into()] } else { q.artists.clone() },
            album: q.album.clone(),
            duration: q.duration,
            tier: Some(tier),
            kind_hint: self.plans.lock().lyrics.as_ref().map(|l| l.kind),
            note,
        }
    }
}

impl LyricsProvider for Pretender {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &'static str {
        KNOWN_PROVIDERS.iter().find(|p| p.id == self.id).map_or(self.id, |p| p.name)
    }

    fn ready(&self) -> Result<(), String> {
        Ok(())
    }

    fn lookup<'a>(&'a self, q: &'a TrackQuery) -> BoxFuture<'a, ProviderResult<Option<(Candidate, Lyrics)>>> {
        Box::pin(async move { Ok(self.answer().await?.map(|lyrics| (self.candidate(q, MatchTier::Exact), lyrics))) })
    }

    fn search<'a>(&'a self, q: &'a TrackQuery) -> BoxFuture<'a, ProviderResult<Vec<Candidate>>> {
        Box::pin(async move {
            let found = self.answer().await?.is_some();
            let tiers = [MatchTier::Exact, MatchTier::Version, MatchTier::OtherArtist];
            Ok(if found { tiers.into_iter().map(|t| self.candidate(q, t)).collect() } else { Vec::new() })
        })
    }

    fn fetch<'a>(&'a self, _: &'a Candidate) -> BoxFuture<'a, ProviderResult<Lyrics>> {
        Box::pin(async move { self.answer().await?.ok_or(ProviderError::NotFound) })
    }
}

fn person(role: &str, name: &str) -> Contributor {
    Contributor {
        role: role.into(),
        name: name.into(),
        url: None,
        avatar: None,
    }
}

fn credits(id: &str) -> Credits {
    let mut credits = Credits {
        provider: provider_name(id).into(),
        ..Default::default()
    };
    match id {
        spicy::ID => {
            credits.provider_url = Some("https://spicylyrics.org".into());
            credits.source = Some("Test source".into());
            credits.songwriters = vec!["Test Writer".into(), "Second Writer".into()];
            credits.contributors = vec![person("maker", "Test Maker"), person("uploader", "Test Uploader")];
        }
        lrcred::ID => credits.provider_url = Some("https://lrc.red".into()),
        unison::ID => {
            credits.provider_url = Some("https://unison.betterlyrics.org".into());
            credits.provider_credit = Some("Lyrics from Unison".into());
            credits.contributors = vec![person("submitted by", "Test Submitter")];
        }
        lrcmux::ID => {
            credits.source = Some("Test source".into());
            credits.source_tag = credits.source.clone();
        }
        lrclib::ID => credits.provider_url = Some("https://lrclib.net".into()),
        _ => credits.source = Some("test.ttml".into()),
    }
    credits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dev::songs;
    use crate::lyrics::SyncKind;
    use crate::providers::cache::Cache;
    use crate::providers::resolve::resolve;

    fn setup() -> (Plans, Registry, Cache, TrackQuery) {
        let plans = Plans::default();
        plans.sing(Some(songs::plain(SyncKind::Syllable)));
        let registry = plans.registry(&Config::default());
        let cache = Cache::new(std::env::temp_dir().join("rhylo-tests-nowhere"), 1, false);
        let q = TrackQuery {
            title: "Song".into(),
            artists: vec!["Artist".into()],
            ..Default::default()
        };
        (plans, registry, cache, q)
    }

    #[tokio::test]
    async fn the_planned_provider_wins_the_real_lookup() {
        let (plans, registry, cache, q) = setup();
        plans.only(lrclib::ID);
        let out = resolve(&registry, &cache, &q, None, false).await;
        let found = out.result.unwrap();
        assert_eq!((found.candidate.provider.as_str(), found.lyrics.credits.provider.as_str()), (lrclib::ID, lrclib::NAME));
    }

    #[tokio::test]
    async fn rate_limits_reach_the_outcome() {
        let (plans, registry, cache, q) = setup();
        plans.answer_all(&Answer::quick(Reply::Fail(ProviderError::RateLimited(Some(30)))));
        let out = resolve(&registry, &cache, &q, None, false).await;
        assert!(out.result.is_none() && !out.rate_limits.is_empty());
    }
}
