use std::time::{Duration, Instant};

use super::super::sdk::FORMAT_NAME;
use super::view::{bytes, grouped, millis, missed, speed, tally, uptime, usage};
use super::{Lines, Pace, Rendering, Snapshot, Song, Stream, System};
use crate::app::App;
use crate::desktop::icons::Icon;
use crate::desktop::ndi_view::{Group, Page, Tone};
use crate::player::Status;
use crate::ui::draw::fmt_time;

fn row(label: &str, value: impl Into<String>) -> (String, String) {
    (label.to_string(), value.into())
}

fn time(song: &Song, now: Instant, at: Instant) -> String {
    let position = fmt_time(song.position_at(now.saturating_duration_since(at)));
    let place = song.length.map_or(position.clone(), |l| format!("{position} of {}", fmt_time(l)));
    if song.status == Status::Playing { place } else { format!("{place}, paused") }
}

fn playing(s: &Snapshot, now: Instant) -> Group {
    let mut rows = Vec::new();
    match &s.song {
        Some(song) => {
            rows.push(row("Song", &song.title));
            rows.push(row("Artist", &song.artist));
            rows.push(row("Album", &song.album));
            rows.push(row("Time", time(song, now, s.at)));
            rows.push(row("Player", &song.player));
            rows.push(row("Lyrics", &s.lines.source));
            rows.push(row("Line", if s.lines.current.is_empty() { "♪" } else { &s.lines.current }));
            rows.push(row("Next", &s.lines.next));
        }
        None => rows.push(row("Song", "nothing is playing")),
    }
    rows.retain(|(label, value)| label == "Next" || !value.is_empty());
    for (_, value) in &mut rows {
        if value.is_empty() {
            value.push('–');
        }
    }
    Group {
        title: "Now playing",
        icon: Icon::MUSIC,
        rows,
    }
}

fn stream(s: &Snapshot) -> Group {
    let n = &s.stream;
    let mut rows = vec![row("Receivers", if n.receivers == 0 { "none".into() } else { n.receivers.to_string() })];
    rows.extend(n.addresses.iter().map(|a| row("From", a)));
    rows.extend([
        row("Tally", tally(n)),
        row("Running for", uptime(n.uptime)),
        row("Sent", format!("{} frames", grouped(n.sent))),
        row("Format", n.format),
        row("NDI runtime", if n.runtime.is_empty() { "not reported" } else { &n.runtime }),
    ]);
    Group {
        title: "Stream",
        icon: Icon::BROADCAST,
        rows,
    }
}

fn rendering(s: &Snapshot) -> Group {
    let r = &s.rendering;
    Group {
        title: "Rendering",
        icon: Icon::GAUGE,
        rows: vec![
            row("Speed", speed(r).0),
            row("Frame time", r.frame.map_or("none yet".into(), millis)),
            row("Slowest frame", if r.frame.is_some() { millis(r.worst) } else { "none yet".into() }),
            row("Missed", missed(r)),
            row("Picture", format!("{}×{}", r.size.0, r.size.1)),
            row("Card", &r.adapter),
        ],
    }
}

fn system(s: &Snapshot) -> Group {
    let u = &s.system;
    let none = || "not reported".to_string();
    Group {
        title: "System",
        icon: Icon::ACTIVITY,
        rows: vec![
            row("Processor", usage(u.cpu, u.cpu_all)),
            row("Graphics", usage(u.gpu, u.gpu_all)),
            row("Rhylo's memory", u.memory.map_or_else(none, bytes)),
            row("System memory", u.memory_all.map_or_else(none, |(used, all)| format!("{} of {}", bytes(used), bytes(all)))),
        ],
    }
}

pub fn sample(app: &App, receivers: u32, now: Instant) -> Snapshot {
    let live = receivers > 0;
    let moving = live && app.clock.is_playing();
    let early = app.cfg.sync.offset_ms + app.track_offset_ms() + app.cfg.scroll.lead_ms as i64;
    Snapshot {
        at: now,
        stream: Stream {
            source: format!("TEST ({})", app.cfg.ndi.source_name()),
            runtime: "test".into(),
            format: FORMAT_NAME,
            uptime: Duration::from_secs(754),
            receivers,
            addresses: (1..=receivers).map(|i| format!("192.168.1.{}", 20 + i)).collect(),
            program: live,
            preview: false,
            sent: if live { 41_230 } else { 754 },
        },
        rendering: Rendering {
            size: app.cfg.ndi.size(),
            pace: match (live, moving) {
                (false, _) => Pace::Idle,
                (true, false) => Pace::Still,
                (true, true) => Pace::Moving,
            },
            fps: if moving { app.cfg.ndi.rate() } else { 1.0 },
            target_fps: if live { app.cfg.ndi.rate() } else { 1.0 },
            frame: Some(Duration::from_micros(5200)),
            worst: Duration::from_micros(19_400),
            late: 3,
            dropped: 0,
            adapter: "Test card".into(),
        },
        song: Song::of(app, now),
        lines: Lines::of(app, app.position(now) + early as f64 / 1000.0),
        system: System::default(),
    }
}

pub fn of(s: &Snapshot, now: Instant) -> Page {
    let found = format!("Receivers list it as {}.", s.stream.source);
    let (tone, title, detail) = match s.stream.receivers {
        0 => (Tone::Ready, "Waiting for a receiver".to_string(), format!("{found} It idles until one connects.")),
        1 => (Tone::Live, "Live with 1 receiver".to_string(), found),
        n => (Tone::Live, format!("Live with {n} receivers"), found),
    };
    Page {
        tone,
        title,
        detail,
        groups: vec![playing(s, now), stream(s), rendering(s), system(s)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        Snapshot {
            at: Instant::now(),
            stream: Stream {
                source: "HOST (Rhylo)".into(),
                receivers: 1,
                addresses: vec!["192.168.1.20".into()],
                uptime: Duration::from_secs(75),
                format: "BGRA with alpha",
                ..Stream::default()
            },
            rendering: Rendering {
                size: (1920, 1080),
                pace: Pace::Moving,
                fps: 59.9,
                target_fps: 60.0,
                ..Rendering::default()
            },
            song: Some(Song {
                title: "Song".into(),
                artist: "Artist".into(),
                album: String::new(),
                player: "Player".into(),
                status: Status::Paused,
                position: 62.0,
                length: Some(200.0),
            }),
            lines: Lines::default(),
            system: System::default(),
        }
    }

    fn value<'a>(page: &'a Page, group: &str, label: &str) -> Option<&'a str> {
        let g = page.groups.iter().find(|g| g.title == group)?;
        g.rows.iter().find(|(l, _)| l == label).map(|(_, v)| v.as_str())
    }

    #[test]
    fn the_page_tells_who_watches_and_what_plays() {
        let mut s = snapshot();
        let page = of(&s, s.at);
        assert_eq!((page.tone, page.title.as_str()), (Tone::Live, "Live with 1 receiver"));
        assert_eq!(value(&page, "Stream", "From"), Some("192.168.1.20"));
        assert_eq!(value(&page, "Stream", "Running for"), Some("1:15"));
        assert_eq!(value(&page, "Now playing", "Time"), Some("1:02 of 3:20, paused"));
        assert_eq!(value(&page, "Now playing", "Album"), None);
        assert_eq!(value(&page, "Now playing", "Next"), Some("–"));
        assert_eq!(value(&page, "Rendering", "Speed"), Some("59.9 of 60 fps"));
        assert_eq!(value(&page, "System", "System memory"), Some("not reported"));
        s.stream.receivers = 0;
        s.stream.addresses.clear();
        s.song = None;
        let page = of(&s, s.at);
        assert_eq!(page.tone, Tone::Ready);
        assert_eq!(value(&page, "Stream", "Receivers"), Some("none"));
        assert_eq!(value(&page, "Now playing", "Song"), Some("nothing is playing"));
    }
}
