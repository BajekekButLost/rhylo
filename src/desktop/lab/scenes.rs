use std::time::{Duration, Instant};

use super::stage::{Later, Order, Stage};
use crate::app::{Overlay, sandbox};
use crate::config::{ImmersiveCover, Preset, Scenery, SongSide, VisualStyle, WindowLayout};
use crate::covers::CoverChoice;
use crate::covers::store::Found;
use crate::desktop::icons::Icon;
use crate::dev::provider::{Answer, Reply};
use crate::dev::songs::{self, Cover, Song};
use crate::dev::{clips, releases};
use crate::library::{Entry, Library, Source};
use crate::lyrics::formats::Format;
use crate::lyrics::{Lyrics, SyncKind};
use crate::player::{MediaKind, PlayerEvent, Status};
use crate::providers::{KNOWN_PROVIDERS, ProviderError, TrackQuery, lrclib, lrcmux, lrcred, local, spicy, spicy_sdk, unison};
use crate::ui::keys::Action;
use crate::update::Status as Update;
#[cfg(not(windows))]
use crate::widget::ndi::session::{Staged, Trouble};

const FOREVER: Duration = Duration::from_secs(3600);
const CLICKS_FROM: usize = 110;
const SLOW_START: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Startup,
    Updates,
    Dialogs,
    Messages,
    Player,
    Lyrics,
    Scrolling,
    Look,
    Covers,
    Providers,
    Spicy,
    #[cfg(not(windows))]
    Ndi,
    #[cfg(not(windows))]
    Widget,
}

impl Group {
    pub const ALL: &'static [Group] = &[
        Group::Startup,
        Group::Updates,
        Group::Dialogs,
        Group::Messages,
        Group::Player,
        Group::Lyrics,
        Group::Scrolling,
        Group::Look,
        Group::Covers,
        Group::Providers,
        Group::Spicy,
        #[cfg(not(windows))]
        Group::Ndi,
        #[cfg(not(windows))]
        Group::Widget,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Group::Startup => "Startup",
            Group::Updates => "Updates",
            Group::Dialogs => "Dialogs",
            Group::Messages => "Messages",
            Group::Player => "Player",
            Group::Lyrics => "Lyrics",
            Group::Scrolling => "Scrolling",
            Group::Look => "Look",
            Group::Covers => "Covers",
            Group::Providers => "Providers",
            Group::Spicy => "Spicy Lyrics check",
            #[cfg(not(windows))]
            Group::Ndi => "NDI output",
            #[cfg(not(windows))]
            Group::Widget => "Widget and NDI",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Group::Startup => "How the window opens, and the welcome tour.",
            Group::Updates => "Every state of the updater. Nothing is downloaded or installed.",
            Group::Dialogs => "Every dialog, filled with test data.",
            Group::Messages => "The small messages over the lyrics.",
            Group::Player => "What the music player can do and say.",
            Group::Lyrics => "Each kind of lyrics, as a short test song.",
            Group::Scrolling => "Scroll modes and seeking.",
            Group::Look => "Styles, layouts and backgrounds. They stay on until you go back to live.",
            Group::Covers => "Album covers and animated covers.",
            Group::Providers => "Which provider answers, how fast, and with which error.",
            Group::Spicy => "The check Spicy Lyrics sometimes asks for. This one is fake and contacts nobody.",
            #[cfg(not(windows))]
            Group::Ndi => "What the NDI page in the settings can say. None of these starts or stops a real stream.",
            #[cfg(not(windows))]
            Group::Widget => "Runs the widget next to this app. It follows your real player and only shows it.",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Group::Startup => Icon::ROCKET,
            Group::Updates => Icon::UPDATE,
            Group::Dialogs => Icon::WINDOW,
            Group::Messages => Icon::MESSAGE,
            Group::Player => Icon::PLAYER,
            Group::Lyrics => Icon::VOCALS,
            Group::Scrolling => Icon::SCROLL,
            Group::Look => Icon::PALETTE,
            Group::Covers => Icon::IMAGE,
            Group::Providers => Icon::LAYERS,
            Group::Spicy => Icon::SHIELD,
            #[cfg(not(windows))]
            Group::Ndi => Icon::BROADCAST,
            #[cfg(not(windows))]
            Group::Widget => Icon::MUSIC,
        }
    }

    pub fn simulated(self) -> bool {
        match self {
            #[cfg(not(windows))]
            Group::Widget => false,
            _ => true,
        }
    }
}

pub struct Scene {
    pub group: Group,
    pub name: &'static str,
    pub about: &'static str,
    pub run: fn(&mut Stage),
}

const fn scene(group: Group, name: &'static str, about: &'static str, run: fn(&mut Stage)) -> Scene {
    Scene { group, name, about, run }
}

pub const SCENES: &[Scene] = &[
    scene(Group::Startup, "Intro", "The logo and the wave", |s| intro(s, Duration::ZERO)),
    scene(Group::Startup, "Intro with an update", "The update dialog opens with the app", |s| {
        s.app.replay_update_intro();
    }),
    scene(Group::Startup, "Slow intro", "The app needs 3 seconds to load", |s| intro(s, SLOW_START)),
    scene(Group::Startup, "First welcome", "What a new user sees", |s| tour(s, true, false)),
    scene(Group::Startup, "Welcome back", "The tour changed since the last visit", |s| tour(s, true, true)),
    scene(Group::Startup, "Tour", "Started from Settings, without the welcome", |s| tour(s, false, false)),
    scene(Group::Startup, "End of the tour", "The reveal after “Start listening”", |s| {
        s.app.begin_onboarding(false, false);
        s.after(1500, |s| s.app.leave_onboarding(false));
    }),

    scene(Group::Updates, "Checking", "Waiting for GitHub, shown in Settings", |s| {
        s.app.show_update(Update::Checking, false);
        settings(s, "Updates");
    }),
    scene(Group::Updates, "Up to date", "Shown in Settings", |s| {
        s.app.show_update(Update::UpToDate, false);
        settings(s, "Updates");
    }),
    scene(Group::Updates, "Available", "This copy can update itself", |s| available(s, releases::own())),
    scene(Group::Updates, "Available as a package", "Asks for a password first", |s| available(s, releases::package())),
    scene(Group::Updates, "Available for Flatpak", "With a command to copy", |s| available(s, releases::flatpak())),
    scene(Group::Updates, "Available as an AppImage", "Only a download link", |s| available(s, releases::app_image())),
    scene(Group::Updates, "Eight releases behind", "Very long notes", |s| available(s, releases::far_behind())),
    scene(Group::Updates, "Downloading", "Runs to the end and installs", |s| downloading(s, None)),
    scene(Group::Updates, "Download that fails", "Breaks off at the end", |s| downloading(s, Some("the connection was lost"))),
    scene(Group::Updates, "Installing", "Stays on the last step", |s| {
        let release = releases::package();
        let total = release.asset.as_ref().map_or(1, |a| a.size);
        s.app.show_update(Update::Downloading { release, done: total, total }, true);
    }),
    scene(Group::Updates, "Installed", "Waiting for a restart", |s| {
        let path = s.app.sandbox.as_ref().map(|b| b.home().join("rhylo")).unwrap_or_default();
        s.app.show_update(Update::Installed { release: releases::own(), path }, true);
    }),
    scene(Group::Updates, "Failed", "With a retry button", |s| {
        s.app.show_update(Update::Available(releases::own()), true);
        s.app.show_update(Update::Failed("the download does not match its checksum".into()), false);
    }),
    scene(Group::Updates, "Skipped version", "Only Settings still offers it", |s| {
        s.app.show_update(Update::Available(releases::own()), true);
        s.app.press(crossterm::event::KeyCode::Char('s'));
    }),

    scene(Group::Dialogs, "Settings: Providers", "", |s| settings(s, "Providers")),
    scene(Group::Dialogs, "Settings: Player", "", |s| settings(s, "Player")),
    scene(Group::Dialogs, "Settings: Appearance", "", |s| settings(s, "Appearance")),
    scene(Group::Dialogs, "Settings: Scenery", "", |s| settings(s, "Scenery")),
    scene(Group::Dialogs, "Settings: Window", "", |s| settings(s, "Window")),
    scene(Group::Dialogs, "Settings: Performance", "", |s| settings(s, "Performance")),
    scene(Group::Dialogs, "Settings: Animated covers", "", |s| settings(s, "Animated covers")),
    scene(Group::Dialogs, "Settings: Scrolling", "", |s| settings(s, "Scrolling")),
    scene(Group::Dialogs, "Settings: Lyrics", "", |s| settings(s, "Lyrics")),
    scene(Group::Dialogs, "Settings: Sync", "", |s| settings(s, "Sync")),
    scene(Group::Dialogs, "Settings: Controls", "", |s| settings(s, "Controls")),
    scene(Group::Dialogs, "Settings: Cache", "", |s| settings(s, "Cache")),
    scene(Group::Dialogs, "Settings: Updates", "", |s| settings(s, "Updates")),
    scene(Group::Dialogs, "Settings: About", "", |s| settings(s, "About")),
    scene(Group::Dialogs, "Players", "Three test players", |s| s.act(Action::Players)),
    scene(Group::Dialogs, "Syncs: searching", "No provider has answered yet", |s| syncs(s, Answer::slow(Reply::Lyrics, FOREVER))),
    scene(Group::Dialogs, "Syncs: results", "Every provider found something", |s| syncs(s, Answer::quick(Reply::Lyrics))),
    scene(Group::Dialogs, "Syncs: nothing found", "", |s| syncs(s, Answer::quick(Reply::Nothing))),
    scene(Group::Dialogs, "Syncs: errors", "Every provider fails", |s| syncs(s, Answer::quick(Reply::Fail(ProviderError::Network("connection refused".into()))))),
    scene(Group::Dialogs, "Library: full", "24 saved syncs", |s| library(s, 24)),
    scene(Group::Dialogs, "Library: empty", "", |s| library(s, 0)),
    scene(Group::Dialogs, "Library: import", "The form for a new sync", |s| {
        library(s, 3);
        if let Overlay::Library(d) = &mut s.app.overlay {
            d.open_import();
        }
    }),
    scene(Group::Dialogs, "Library: error", "The import did not work", |s| {
        library(s, 3);
        if let Overlay::Library(d) = &mut s.app.overlay {
            d.open_import();
            d.error = Some("There are no lyrics in this file".into());
        }
    }),
    scene(Group::Dialogs, "Animated artwork", "With nine albums to choose", |s| artwork_picker(s, true)),
    scene(Group::Dialogs, "Animated artwork: error", "The search did not work", |s| artwork_picker(s, false)),
    scene(Group::Dialogs, "Right-click menu", "In the middle of the window", |s| s.order(Order::Menu)),

    scene(Group::Messages, "Short", "", |s| s.app.notify("Copied")),
    scene(Group::Messages, "Long", "Has to wrap or shorten", |s| {
        s.app.notify("This is a very long message that a narrow window can't show on one line, so it has to wrap or be cut off without covering the controls")
    }),
    scene(Group::Messages, "Many in a row", "12 messages in 3 seconds", |s| {
        s.repeat(250, 12, |s, i| s.app.notify(format!("Message {} of 12", i + 1)));
    }),
    scene(Group::Messages, "Rate limited", "Every provider asks to wait", |s| fails(s, ProviderError::RateLimited(Some(42)))),
    scene(Group::Messages, "Broken settings file", "", |s| {
        s.app.notify("The config file has a mistake, keeping the current settings: expected `,` or `}` at line 12 column 5")
    }),
    scene(Group::Messages, "Locked setting", "Set by a launch flag", |s| s.app.notify("That setting is locked by a launch flag for this session")),
    scene(Group::Messages, "Controls not allowed", "The player refuses them", |s| {
        s.app.sim(|p| p.caps.can_control = false);
        s.act(Action::PlayPause);
    }),

    scene(Group::Player, "Playing", "Everything works", |s| s.app.sim_status(Status::Playing)),
    scene(Group::Player, "Paused", "", |s| s.app.sim_status(Status::Paused)),
    scene(Group::Player, "Stopped", "", |s| s.app.sim_status(Status::Stopped)),
    scene(Group::Player, "No player", "", |s| {
        s.app.sim_event(PlayerEvent::Active(None));
        s.app.sim_event(PlayerEvent::Players(Vec::new()));
    }),
    scene(Group::Player, "No song", "A player without a track", |s| {
        s.app.sim(|p| p.songs.clear());
        s.app.sim_status(Status::Stopped);
        s.sandbox(|b| b.player.refill());
    }),
    scene(Group::Player, "Player error", "The media bus is gone", |s| {
        s.app.sim_event(PlayerEvent::Active(None));
        s.app.sim_event(PlayerEvent::Error("could not reach the media bus".into()));
    }),
    scene(Group::Player, "Advertisement", "", |s| s.play(Song::of_kind("Advertisement", MediaKind::Ad))),
    scene(Group::Player, "Podcast", "", |s| s.play(Song::of_kind("Test Episode", MediaKind::Episode))),
    scene(Group::Player, "No seeking", "", |s| s.app.sim(|p| p.caps.can_seek = false)),
    scene(Group::Player, "No controls", "", |s| s.app.sim(|p| p.caps.can_control = false)),
    scene(Group::Player, "No volume", "The slider disappears", |s| s.app.sim(|p| p.volume = None)),
    scene(Group::Player, "No length", "The song's length is unknown", |s| {
        let mut song = Song::new("No Length", Cover::Ocean, Some(songs::plain(SyncKind::Syllable)));
        song.track.length = None;
        s.play(song);
    }),
    scene(Group::Player, "Very long names", "Title, artists and album", |s| {
        let title = "A Test Song Whose Title Goes On and On Until It Can't Possibly Fit Into the Header Anymore (Extended Remastered Deluxe Version)";
        let artists = ["The First Extremely Long Artist Name", "The Second Extremely Long Artist Name", "Yet Another One"];
        s.play(Song::new(title, Cover::Sunset, Some(songs::plain(SyncKind::Syllable))).by(&artists));
    }),
    scene(Group::Player, "Next song", "", |s| s.act(Action::Next)),
    scene(Group::Player, "Skip quickly", "15 songs in 3 seconds", |s| s.repeat(200, 15, |s, _| s.act(Action::Next))),
    scene(Group::Player, "Switch player", "The same song in another player", |s| {
        s.app.sim(|p| {
            let (name, process) = if p.info.identity == "Test player" { ("Another player", "another-player") } else { ("Test player", "rhylo-test") };
            p.info = sandbox::player(name, process);
        });
    }),
    scene(Group::Player, "Jumpy position", "The player reports wrong times for 12 s", |s| {
        let (start, from) = (Instant::now(), s.app.position(Instant::now()));
        s.repeat(250, 48, move |s, i| {
            let wrong = [0.0, 0.35, -0.3, 0.1, -0.15, 0.25][i % 6];
            s.app.sim_report((from + start.elapsed().as_secs_f64() + wrong).max(0.0));
        });
    }),
    scene(Group::Player, "Frozen position", "The player repeats one time for 6 s", |s| {
        let at = s.app.position(Instant::now());
        s.repeat(250, 24, move |s, _| s.app.sim_report(at));
    }),

    scene(Group::Lyrics, "Word by word", "", |s| sing(s, "Word by Word", songs::plain(SyncKind::Syllable))),
    scene(Group::Lyrics, "Line by line", "", |s| sing(s, "Line by Line", songs::plain(SyncKind::Line))),
    scene(Group::Lyrics, "Not synced", "", |s| sing(s, "Not Synced", songs::plain(SyncKind::Static))),
    scene(Group::Lyrics, "No lyrics", "", |s| s.play(Song::new("No Lyrics", Cover::Dark, None))),
    scene(Group::Lyrics, "Loading", "No answer ever comes", |s| {
        s.sandbox(|b| b.plans.answer_all(&Answer::slow(Reply::Lyrics, FOREVER)));
        sing(s, "Still Loading", songs::plain(SyncKind::Syllable));
    }),
    scene(Group::Lyrics, "Instrumental", "", |s| sing(s, "Instrumental", songs::instrumental())),
    scene(Group::Lyrics, "Overlapping lines", "Every second line starts early", |s| sing(s, "Overlapping Lines", songs::overlapping())),
    scene(Group::Lyrics, "Background vocals", "", |s| sing(s, "Background Vocals", songs::background())),
    scene(Group::Lyrics, "Interludes", "Pauses of 5 to 18 seconds", |s| sing(s, "Interludes", songs::interludes())),
    scene(Group::Lyrics, "Duet", "Lines on both sides", |s| sing(s, "Duet", songs::duet())),
    scene(Group::Lyrics, "Right to left", "Arabic and Hebrew", |s| sing(s, "Right to Left", songs::right_to_left())),
    scene(Group::Lyrics, "Japanese", "With romanization", |s| {
        s.tune(|c| c.lyrics.romanization = true);
        sing(s, "Japanese", songs::japanese());
    }),
    scene(Group::Lyrics, "Translation", "Spanish with English below", |s| {
        s.tune(|c| c.lyrics.translation = true);
        sing(s, "Translation", songs::translated());
    }),
    scene(Group::Lyrics, "Very long lines", "And one endless word", |s| sing(s, "Very Long Lines", songs::long_lines())),
    scene(Group::Lyrics, "Very fast lines", "Two lines a second", |s| sing(s, "Very Fast Lines", songs::fast())),
    scene(Group::Lyrics, "500 lines", "20 minutes of lyrics", |s| sing(s, "500 Lines", songs::many())),

    scene(Group::Scrolling, "Standard", "Staggered and smooth off", |s| scroll_mode(s, false, false)),
    scene(Group::Scrolling, "Staggered", "Lines follow one after another", |s| scroll_mode(s, true, false)),
    scene(Group::Scrolling, "Smooth", "The page moves like on a spring", |s| scroll_mode(s, false, true)),
    scene(Group::Scrolling, "Staggered and smooth", "Both at once", |s| scroll_mode(s, true, true)),
    scene(Group::Scrolling, "Line inside a line", "The scroll stays on the long one", |s| sing(s, "Line Inside a Line", songs::nested())),
    scene(Group::Scrolling, "Background over the next line", "The scroll moves on without waiting", |s| background_vocals(s, false)),
    scene(Group::Scrolling, "Wait for background", "The same song, but the scroll waits", |s| background_vocals(s, true)),
    scene(Group::Scrolling, "Line too short to stop at", "It ends while the scroll still moves", |s| sing(s, "Line Too Short to Stop At", songs::passed_by())),
    scene(Group::Scrolling, "Lines out of order", "The scroll never goes back", |s| sing(s, "Lines Out of Order", songs::out_of_order())),
    scene(Group::Scrolling, "Seek forward", "Six jumps of 8 lines", |s| scrolled(s, |s| s.repeat(900, 6, |s, i| s.seek_line(8 * (i + 1))))),
    scene(Group::Scrolling, "Seek back", "Six jumps of 8 lines", |s| scrolled(s, |s| s.repeat(900, 7, |s, i| s.seek_line(60 - 8 * i)))),
    scene(Group::Scrolling, "Seek at random", "40 jumps in 5 seconds", |s| {
        scrolled(s, |s| s.repeat(125, 40, |s, i| s.seek_line((i * 7919 + 13) % 120)));
    }),
    scene(Group::Scrolling, "Click backwards", "One line back, 30 times", |s| {
        scrolled(s, |s| s.repeat(140, 30, |s, i| s.seek_line(40 - i)));
    }),
    scene(Group::Scrolling, "Random clicks back", "24 in each of the 4 scroll modes", |s| scrolled(s, click_back_in_every_mode)),
    scene(Group::Scrolling, "Scroll by hand","Then the lyrics return on their own", |s| {
        scrolled(s, |s| {
            s.seek_line(10);
            s.repeat(60, 25, |s, _| s.app.scroll_by(2.0));
        });
    }),

    scene(Group::Look, "Rise", "", |s| s.tune(|c| c.appearance.style = VisualStyle::Rise)),
    scene(Group::Look, "Flow", "", |s| s.tune(|c| c.appearance.style = VisualStyle::Flow)),
    scene(Group::Look, "Preset: Rhylo", "", |s| s.tune(|c| Preset::Rhylo.apply(c))),
    scene(Group::Look, "Preset: Spicy Lyrics", "", |s| s.tune(|c| Preset::SpicyLyrics.apply(c))),
    scene(Group::Look, "Immersive cover off", "", |s| s.tune(|c| c.desktop.immersive_cover = ImmersiveCover::Off)),
    scene(Group::Look, "Immersive when animated", "", |s| s.tune(|c| c.desktop.immersive_cover = ImmersiveCover::Animated)),
    scene(Group::Look, "Immersive cover on", "Needs a wide window", |s| {
        s.tune(|c| {
            c.desktop.immersive_cover = ImmersiveCover::On;
            c.desktop.layout = WindowLayout::Auto;
        });
    }),
    scene(Group::Look, "Expanded immersive cover", "Half of the window", |s| {
        s.tune(|c| {
            c.desktop.immersive_cover = ImmersiveCover::On;
            c.desktop.expand_immersive_cover = ImmersiveCover::On;
            c.desktop.layout = WindowLayout::Auto;
        });
    }),
    scene(Group::Look, "Song on the left", "", |s| s.tune(|c| c.desktop.song_side = SongSide::Left)),
    scene(Group::Look, "Song on the right", "", |s| s.tune(|c| c.desktop.song_side = SongSide::Right)),
    scene(Group::Look, "Narrow window", "460 × 760", |s| s.order(Order::Size(460.0, 760.0))),
    scene(Group::Look, "Wide window", "1440 × 860", |s| s.order(Order::Size(1440.0, 860.0))),
    scene(Group::Look, "Fullscreen", "", |s| s.order(Order::Fullscreen(true))),
    scene(Group::Look, "Leave fullscreen", "", |s| s.order(Order::Fullscreen(false))),
    scene(Group::Look, "Moving background", "", |s| s.tune(|c| c.desktop.scenery = Scenery::Drift)),
    scene(Group::Look, "Still background", "", |s| s.tune(|c| c.desktop.scenery = Scenery::Still)),
    scene(Group::Look, "Plain background", "", |s| s.tune(|c| c.desktop.scenery = Scenery::Solid)),

    scene(Group::Covers, "No cover", "", |s| covered(s, "No Cover", Cover::Missing)),
    scene(Group::Covers, "Light cover", "", |s| covered(s, "Light Cover", Cover::Light)),
    scene(Group::Covers, "Dark cover", "", |s| covered(s, "Dark Cover", Cover::Dark)),
    scene(Group::Covers, "Colourful cover", "", |s| covered(s, "Colourful Cover", Cover::Colourful)),
    scene(Group::Covers, "Broken cover", "The download fails", |s| covered(s, "Broken Cover", Cover::Broken)),
    scene(Group::Covers, "Animated cover", "Square and tall, needs ffmpeg", |s| {
        s.tune(|c| c.desktop.animated_covers.enabled = true);
        covered(s, "Animated Cover", Cover::Sunset);
        with_clip(s, |s, id, _| s.app.sim_cover(CoverChoice::Own { id }));
    }),
    scene(Group::Covers, "Quick changes", "12 covers in 5 seconds", |s| {
        s.repeat(420, 12, |s, i| {
            let cover = [Cover::Colourful, Cover::Dark, Cover::Light, Cover::Ocean, Cover::Missing][i % 5];
            covered(s, &format!("Cover {}", i + 1), cover);
        });
    }),

    scene(Group::Providers, "Spicy Lyrics", "With its credits", |s| from(s, spicy::ID)),
    scene(Group::Providers, "lrc.red", "With its credits", |s| from(s, lrcred::ID)),
    scene(Group::Providers, "Better Lyrics", "With its credits", |s| from(s, unison::ID)),
    scene(Group::Providers, "lrcmux", "With its credits", |s| from(s, lrcmux::ID)),
    scene(Group::Providers, "LRCLIB", "With its credits", |s| from(s, lrclib::ID)),
    scene(Group::Providers, "Local library", "With its credits", |s| from(s, local::ID)),
    scene(Group::Providers, "Nobody has it", "", |s| answers(s, Answer::quick(Reply::Nothing))),
    scene(Group::Providers, "Rate limited", "", |s| fails(s, ProviderError::RateLimited(Some(30)))),
    scene(Group::Providers, "No network", "", |s| fails(s, ProviderError::Network("connection refused".into()))),
    scene(Group::Providers, "Server error", "HTTP 503", |s| fails(s, ProviderError::Http(503, "service unavailable".into()))),
    scene(Group::Providers, "Broken answer", "Not the expected format", |s| fails(s, ProviderError::Parse("unexpected end of file".into()))),
    scene(Group::Providers, "Slow answer", "4 seconds", |s| answers(s, Answer::slow(Reply::Lyrics, Duration::from_secs(4)))),

    scene(Group::Spicy, "Check appears", "Click it or press “Not now”", |_| spicy_sdk::pretend(Some(check()))),
    scene(Group::Spicy, "Check goes away", "Solved after 2.5 seconds", |s| {
        spicy_sdk::pretend(Some(check()));
        s.after(2500, |_| spicy_sdk::pretend(None));
    }),

    #[cfg(not(windows))]
    scene(Group::Ndi, "Runtime missing", "Nothing to stream with", |s| ndi(s, Staged::failed(Trouble::Missing))),
    #[cfg(not(windows))]
    scene(Group::Ndi, "Name taken", "Another program uses the source name", |s| ndi(s, Staged::failed(Trouble::Taken(s.app.cfg.ndi.source_name())))),
    #[cfg(not(windows))]
    scene(Group::Ndi, "Stream failed", "It stopped on its own", |s| ndi(s, Staged::failed(Trouble::Crashed))),
    #[cfg(not(windows))]
    scene(Group::Ndi, "Waiting", "Running without a receiver", |s| ndi(s, Staged::running(0))),
    #[cfg(not(windows))]
    scene(Group::Ndi, "Live", "With one receiver", |s| ndi(s, Staged::running(1))),

    #[cfg(not(windows))]
    scene(Group::Widget, "Widget", "Lyrics at the bottom of the screen", |s| s.order(Order::Spawn(&["--name", "test"]))),
    #[cfg(not(windows))]
    scene(Group::Widget, "Full widget", "Covers the screen, clicks go through", |s| s.order(Order::Spawn(&["--name", "test", "--full"]))),
    #[cfg(not(windows))]
    scene(Group::Widget, "Stop the widgets", "Closes the ones started here", |s| s.order(Order::StopSpawned)),
    #[cfg(not(windows))]
    scene(Group::Widget, "Look for NDI", "Only checks for the library", |s| {
        let found = crate::widget::ndi_available();
        s.app.notify(match found {
            Ok(()) => "The NDI library is installed".to_string(),
            Err(e) => format!("No NDI: {e}"),
        });
    }),
];

fn intro(s: &mut Stage, hold: Duration) {
    s.order(Order::Intro { hold, tour: false });
}

fn tour(s: &mut Stage, welcome: bool, again: bool) {
    s.app.begin_onboarding(welcome, again);
    if welcome {
        s.order(Order::Intro { hold: Duration::ZERO, tour: true });
    }
}

fn available(s: &mut Stage, release: crate::update::Release) {
    s.app.show_update(Update::Available(release), true);
}

fn downloading(s: &mut Stage, error: Option<&str>) {
    let release = releases::own();
    let total = release.asset.as_ref().map_or(1, |a| a.size);
    s.sandbox(|b| b.update_error = error.map(String::from));
    s.app.show_update(Update::Downloading { release, done: 0, total }, true);
}

fn settings(s: &mut Stage, title: &str) {
    s.act(Action::Settings);
    if let Overlay::Settings(state) = &mut s.app.overlay {
        state.section = state.sections(&s.app.cfg).iter().position(|section| section.title == title).unwrap_or(0);
        state.item = 0;
        state.page = None;
    }
}

#[cfg(not(windows))]
fn ndi(s: &mut Stage, staged: Staged) {
    s.sandbox(|b| b.ndi = Some(staged));
    s.tune(|c| c.ndi.enabled = true);
    settings(s, crate::ui::ndi_settings::SECTION);
}

fn syncs(s: &mut Stage, answer: Answer) {
    s.sandbox(|b| b.plans.answer_all(&answer));
    s.app.forget_syncs();
    s.act(Action::Syncs);
}

fn library(s: &mut Stage, count: usize) {
    if let Some(b) = s.app.sandbox.as_ref() {
        let _ = std::fs::remove_dir_all(b.home().join("library"));
        let library = Library::new(b.home().join("library"));
        for i in 0..count {
            let _ = library.put(entry(i), "[00:01.00]A test line\n[00:04.00]And another one");
        }
    }
    s.act(Action::Library);
}

fn entry(i: usize) -> Entry {
    let sources = [Source::File(format!("/music/Song {i}.lrc")), Source::Url("https://example.com/song.ttml".into()), Source::Clipboard];
    let track = TrackQuery {
        title: if i % 7 == 3 { format!("A Saved Song with a Really Long Title That Needs to Be Cut, Number {}", i + 1) } else { format!("Saved Song {}", i + 1) },
        artists: vec!["Test Artist".into()],
        duration: Some(180.0 + i as f64),
        ..Default::default()
    };
    let now = crate::library::now();
    Entry {
        id: Library::id_for(&track.key()),
        key: track.key(),
        track,
        source: sources[i % sources.len()].clone(),
        format: None,
        detected: Some(Format::Lrc),
        kind: Some([SyncKind::Line, SyncKind::Syllable, SyncKind::Static][i % 3]),
        watch: i.is_multiple_of(2),
        file: String::new(),
        added_at: now - i as u64 * 86_400,
        updated_at: now,
    }
}

fn artwork_picker(s: &mut Stage, works: bool) {
    s.tune(|c| {
        c.desktop.animated_covers.enabled = true;
        c.appearance.album_art = true;
    });
    let none = Found { album_id: "test".into(), square: None, tall: None };
    let offers = if works { Ok(sandbox::offers(&none)) } else { Err("Could not reach Apple Music".to_string()) };
    s.sandbox(|b| b.offers = offers);
    s.app.open_covers();
}

fn with_clip(s: &mut Stage, then: impl FnOnce(&mut Stage, String, Found) + Send + 'static) {
    let Some(home) = s.app.sandbox.as_ref().map(|b| b.home().to_path_buf()) else { return };
    let client = s.app.client.clone();
    s.work(async move {
        let made = clips::make(home, client).await;
        Box::new(move |s: &mut Stage| match made {
            Ok((id, found)) => then(s, id, found),
            Err(e) => s.app.notify(format!("No test video: {e}")),
        }) as Later
    });
}

fn sing(s: &mut Stage, title: &str, lyrics: Lyrics) {
    s.play(Song::new(title, Cover::Sunset, Some(lyrics)));
}

fn scroll_mode(s: &mut Stage, staggered: bool, smooth: bool) {
    s.tune(|c| (c.scroll.staggered, c.scroll.smooth) = (staggered, smooth));
}

fn background_vocals(s: &mut Stage, hold: bool) {
    s.tune(|c| c.scroll.hold_background = hold);
    sing(s, "Background Over the Next Line", songs::background_over_next());
}

fn click_back_in_every_mode(s: &mut Stage) {
    for (i, (staggered, smooth)) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
        s.after(5000 * i as u64, move |s| {
            scroll_mode(s, staggered, smooth);
            s.app.notify(format!("Staggered {}, smooth {}", if staggered { "on" } else { "off" }, if smooth { "on" } else { "off" }));
            s.repeat(140, 24, |s, i| s.seek_line(CLICKS_FROM - 4 * i - (i * 7919 + 13) % 4));
        });
    }
}

fn covered(s: &mut Stage,title: &str, cover: Cover) {
    s.play(Song::new(title, cover, Some(songs::plain(SyncKind::Syllable))));
}

fn scrolled(s: &mut Stage, then: fn(&mut Stage)) {
    sing(s, "Scrolling", songs::many());
    wait_for_lyrics(s, then, 60);
}

fn wait_for_lyrics(s: &mut Stage, then: fn(&mut Stage), tries: usize) {
    s.after(100, move |s| {
        if s.line_count() > 0 {
            then(s);
        } else if tries > 0 {
            wait_for_lyrics(s, then, tries - 1);
        }
    });
}

fn answers(s: &mut Stage, answer: Answer) {
    s.sandbox(|b| b.plans.answer_all(&answer));
    s.app.sim_song(0);
}

fn fails(s: &mut Stage, error: ProviderError) {
    answers(s, Answer::quick(Reply::Fail(error)));
}

fn from(s: &mut Stage, id: &'static str) {
    s.sandbox(|b| b.plans.only(id));
    s.tune(|c| c.providers.set_enabled(id, true));
    let name = KNOWN_PROVIDERS.iter().find(|p| p.id == id).map_or(id, |p| p.name);
    sing(s, &format!("Lyrics from {name}"), songs::plain(SyncKind::Syllable));
}

fn check() -> image::RgbaImage {
    let (w, h) = (300, 65);
    image::RgbaImage::from_fn(w, h, |x, y| {
        let edge = x < 1 || y < 1 || x >= w - 1 || y >= h - 1;
        let (bx, by) = (x as i32 - 18, y as i32 - 18);
        let inside = (0..28).contains(&bx) && (0..28).contains(&by);
        let border = inside && (bx < 2 || by < 2 || bx >= 26 || by >= 26);
        let text = (62..230).contains(&x) && ((24..30).contains(&y) || (36..42).contains(&y) && x < 180);
        image::Rgba(match (edge || border, text) {
            (true, _) => [150, 150, 158, 255],
            (_, true) => [196, 196, 204, 255],
            _ => [250, 250, 252, 255],
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::config::Config;
    use crate::desktop::lab::stage::Script;
    use crate::term::TermCaps;

    #[test]
    fn every_group_has_scenes_with_their_own_names() {
        for group in Group::ALL {
            let names: Vec<&str> = SCENES.iter().filter(|s| s.group == *group).map(|s| s.name).collect();
            assert!(!names.is_empty(), "{group:?}");
            assert!(names.iter().enumerate().all(|(i, n)| !names[..i].contains(n)), "{group:?}");
        }
    }

    #[test]
    fn every_settings_section_has_a_scene() {
        for section in crate::ui::settings::sections_for(&Config::default(), true, true) {
            assert!(SCENES.iter().any(|s| s.name == format!("Settings: {}", section.title)), "{}", section.title);
        }
    }

    #[tokio::test]
    async fn every_scene_leaves_the_real_app_alone() {
        let (player_tx, mut player_rx) = tokio::sync::mpsc::unbounded_channel();
        let (msg_tx, _msg_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App::new(Config::default(), Config::stamp(), TermCaps::default(), player_tx, msg_tx);
        app.state = crate::state::State { read_only: true, ..Default::default() };
        let (cfg, state, stamp) = (serde_json::to_value(&app.cfg).unwrap(), serde_json::to_value(&app.state).unwrap(), Config::stamp());
        for scene in SCENES.iter().filter(|s| s.group.simulated()) {
            app.enter_sandbox().unwrap();
            let (mut orders, mut script) = (Vec::new(), Script::default());
            (scene.run)(&mut Stage {
                app: &mut app,
                orders: &mut orders,
                script: &mut script,
                now: Instant::now(),
            });
            app.tick(Instant::now());
            app.leave_sandbox();
            assert_eq!(serde_json::to_value(&app.cfg).unwrap(), cfg, "{}", scene.name);
            assert_eq!(serde_json::to_value(&app.state).unwrap(), state, "{}", scene.name);
            assert!(!app.quit && app.restart_into.is_none() && !spicy_sdk::pretending(), "{}", scene.name);
        }
        assert_eq!(Config::stamp(), stamp);
        assert!(player_rx.try_recv().is_err());
    }
}
