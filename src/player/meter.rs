use std::time::Instant;

const FRESH: f64 = 2.5;

#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    pub position: f64,
    pub length: Option<f64>,
    pub stamp: i64,
    pub age: f64,
    pub start: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Meter {
    seen: Option<(i64, f64)>,
    position: f64,
    at: Option<Instant>,
    playing: bool,
    rate: f64,
}

impl Meter {
    pub fn expected(&self, now: Instant) -> f64 {
        let ran = self.at.filter(|_| self.playing).map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f64() * self.rate);
        self.position + ran
    }

    pub fn read(&mut self, timeline: Option<&Timeline>, playing: bool, rate: f64, now: Instant) -> f64 {
        self.position = self.expected(now);
        self.at = Some(now);
        self.playing = playing;
        self.rate = rate;
        if let Some(t) = timeline {
            let reported = (t.stamp, t.position);
            if self.seen != Some(reported) {
                self.seen = Some(reported);
                self.position = t.position + if playing { t.age * rate } else { 0.0 };
            }
            if let Some(length) = t.length {
                self.position = self.position.min(length);
            }
        }
        self.position = self.position.max(0.0);
        self.position
    }

    pub fn new_track(&mut self, timeline: Option<&Timeline>, now: Instant) {
        let covered = timeline.is_some_and(|t| t.age < FRESH || self.seen != Some((t.stamp, t.position)));
        if covered {
            return;
        }
        self.position = 0.0;
        self.at = Some(now);
    }
}

pub fn process_name(id: &str) -> String {
    let name = match id.split_once('!') {
        Some((family, app)) => {
            let package = family.split('_').next().unwrap_or(family);
            let package = package.rsplit('.').next().unwrap_or(package);
            if app.eq_ignore_ascii_case("app") || app.contains('.') { package } else { app }
        }
        None => {
            let file = id.rsplit(['\\', '/']).next().unwrap_or(id);
            let cut = file.len().saturating_sub(4);
            match file.get(cut..) {
                Some(ext) if ext.eq_ignore_ascii_case(".exe") => &file[..cut],
                _ => file.rsplit('.').next().unwrap_or(file),
            }
        }
    };
    name.to_lowercase()
}

pub fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn timeline(position: f64, stamp: i64, age: f64) -> Timeline {
        Timeline {
            position,
            length: Some(200.0),
            stamp,
            age,
            start: 0.0,
        }
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} is not {b}");
    }

    #[test]
    fn runs_on_from_the_last_report() {
        let t0 = Instant::now();
        let mut m = Meter::default();
        let report = timeline(10.0, 1, 4.0);
        close(m.read(Some(&report), true, 1.0, t0), 14.0);
        close(m.read(Some(&timeline(10.0, 1, 5.0)), true, 1.0, t0 + Duration::from_secs(1)), 15.0);
        close(m.read(Some(&timeline(60.0, 2, 0.0)), true, 1.0, t0 + Duration::from_secs(2)), 60.0);
        close(m.expected(t0 + Duration::from_secs(5)), 63.0);
    }

    #[test]
    fn holds_still_while_paused_without_a_new_report() {
        let t0 = Instant::now();
        let mut m = Meter::default();
        m.read(Some(&timeline(10.0, 1, 0.0)), true, 1.0, t0);
        let paused = m.read(Some(&timeline(10.0, 1, 3.0)), false, 1.0, t0 + Duration::from_secs(3));
        close(paused, 13.0);
        close(m.read(Some(&timeline(10.0, 1, 9.0)), false, 1.0, t0 + Duration::from_secs(9)), 13.0);
        m.read(Some(&timeline(10.0, 1, 10.0)), true, 1.0, t0 + Duration::from_secs(10));
        close(m.read(Some(&timeline(10.0, 1, 12.0)), true, 1.0, t0 + Duration::from_secs(12)), 15.0);
    }

    #[test]
    fn a_new_track_starts_over_unless_the_player_already_reported_it() {
        let t0 = Instant::now();
        let mut m = Meter::default();
        m.read(Some(&timeline(10.0, 1, 100.0)), true, 1.0, t0);
        m.new_track(Some(&timeline(10.0, 1, 100.0)), t0);
        close(m.read(Some(&timeline(10.0, 1, 101.0)), true, 1.0, t0 + Duration::from_secs(1)), 1.0);
        let mut m = Meter::default();
        m.read(Some(&timeline(0.5, 2, 0.1)), true, 1.0, t0);
        m.new_track(Some(&timeline(0.5, 2, 0.2)), t0);
        close(m.read(Some(&timeline(0.5, 2, 1.1)), true, 1.0, t0 + Duration::from_secs(1)), 1.6);
    }

    #[test]
    fn never_runs_past_the_end() {
        let mut m = Meter::default();
        close(m.read(Some(&timeline(190.0, 1, 60.0)), true, 1.0, Instant::now()), 200.0);
    }

    #[test]
    fn names_players_after_their_app_ids() {
        assert_eq!(process_name("Spotify.exe"), "spotify");
        assert_eq!(process_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "spotify");
        assert_eq!(process_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "zunemusic");
        assert_eq!(process_name("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"), "applemusicwin");
        assert_eq!(process_name("MSEdge"), "msedge");
        assert_eq!(process_name("com.squirrel.TIDAL.TIDAL"), "tidal");
        assert_eq!(process_name(r"C:\Program Files\foobar2000\foobar2000.exe"), "foobar2000");
        assert_eq!(capitalized("tidal"), "Tidal");
    }
}
