use std::ffi::OsString;
use std::time::Instant;

use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::Fullscreen;

use super::stage::{Order, Stage};
use super::window::Input;
use super::{Act, Facts, Feed, Lab, Lookup, LookupState, Page, Playing, Press, Slide, report, window};
use crate::app::LyricsState;
use crate::desktop::{Shell, UserEvent, intro};
use crate::lyrics::process::{ItemKind, State, state};
use crate::ui::onboarding::Step;

const PAUSED: f64 = 1e-6;

fn widget_args(mut args: Vec<OsString>) -> Vec<OsString> {
    if let Some(at) = args.iter().position(|a| a == "--log-file") {
        args.drain(at..(at + 2).min(args.len()));
    }
    args
}

impl Shell {
    pub(in crate::desktop) fn lab_key(&mut self, key: &Key, repeat: bool, event_loop: &ActiveEventLoop) -> bool {
        let Some(lab) = self.lab.as_mut() else { return false };
        if !matches!(key, Key::Named(NamedKey::F12)) {
            return false;
        }
        if !repeat && lab.taps.tap(Instant::now()) {
            self.open_lab(event_loop);
        }
        true
    }

    fn open_lab(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(lab), Some(host)) = (self.lab.as_mut(), self.gpu.as_ref().map(|g| g.host.clone())) else { return };
        if let Some(opened) = lab.opened.as_ref() {
            opened.window.focus_window();
            return;
        }
        match window::open(event_loop, host, lab.page, self.proxy.clone()) {
            Ok(opened) => {
                lab.opened = Some(opened);
                lab.fed = None;
            }
            Err(e) => self.app().notify(format!("The debug window could not open: {e:#}")),
        }
    }

    pub(in crate::desktop) fn lab_event(&mut self, event: WindowEvent) {
        let Some(lab) = self.lab.as_mut() else { return };
        if matches!(event, WindowEvent::CloseRequested) {
            lab.close();
            return;
        }
        if let (Some(opened), Some(input)) = (lab.opened.as_ref(), Input::of(event)) {
            let _ = opened.tx.send(input);
        }
    }

    pub(in crate::desktop) fn lab_act(&mut self, act: Act) {
        let now = Instant::now();
        match act {
            Act::Press(press) => self.lab_press(press, now),
            Act::Slid(slide, value) => self.lab_slide(slide, value, now),
            Act::Copy(text, done) => self.copy(text, done),
            Act::Lookup(rows) => {
                if let Some(lab) = self.lab.as_mut() {
                    lab.lookups = rows;
                }
            }
            Act::Then(run, job) => {
                if self.lab.as_ref().is_some_and(|l| l.runs == run) {
                    self.on_stage(now, job);
                }
            }
            Act::Failed(e) => {
                if let Some(lab) = self.lab.as_mut() {
                    lab.close();
                }
                self.app().notify(format!("The debug window stopped: {e}"));
            }
        }
        if let Some(lab) = self.lab.as_mut() {
            lab.fed = None;
        }
    }

    fn lab_press(&mut self, press: Press, now: Instant) {
        match press {
            Press::Page(page) => {
                if let Some(lab) = self.lab.as_mut() {
                    lab.page = page;
                }
            }
            Press::Run(index) => self.run_scene(index, now),
            Press::Live => self.back_to_live(now),
            Press::NormalTime => {
                self.set_time(now, 1.0, false);
                self.app().sim(|p| p.speed = 1.0);
            }
            Press::Freeze(on) => {
                let pace = self.lab.as_ref().map_or(1.0, |l| l.time.pace);
                self.set_time(now, pace, on);
            }
            Press::Step => {
                let pace = self.lab.as_ref().map_or(1.0, |l| l.time.pace);
                self.set_time(now, pace, true);
                if let Some(lab) = self.lab.as_mut() {
                    lab.time.step();
                }
                let app = self.app();
                if let Some(speed) = app.sandbox.as_ref().map(|s| s.player.speed) {
                    let at = app.position(now) + super::clock::STEP.as_secs_f64() * speed;
                    app.sim_nudge(at);
                }
                app.dirty = true;
            }
            Press::PlayPause => {
                if self.app().sandbox.is_some() {
                    self.app().on_action(crate::ui::keys::Action::PlayPause);
                }
            }
            Press::Outline(which, on) => {
                if let Some(lab) = self.lab.as_mut() {
                    lab.outlines[which as usize] = on;
                }
                self.app().dirty = true;
            }
            Press::Lookup => self.look_up(),
            Press::CopyReport => {
                let text = self.lab_report(now);
                self.copy(text, "Copied the report");
            }
            _ => {}
        }
    }

    fn lab_slide(&mut self, slide: Slide, value: f64, now: Instant) {
        match slide {
            Slide::Pace => {
                let frozen = self.lab.as_ref().is_some_and(|l| l.time.paused);
                self.set_time(now, value, frozen);
            }
            Slide::Speed => self.app().sim(|p| p.speed = value),
            Slide::Scrub => {
                let app = self.app();
                if app.sandbox.is_some() {
                    app.seek_fraction(value);
                }
            }
        }
    }

    fn set_time(&mut self, now: Instant, pace: f64, paused: bool) {
        let Some(lab) = self.lab.as_mut() else { return };
        lab.time.set(now, pace, paused);
        let rate = lab.time.rate().max(PAUSED);
        self.app().sim_pace(rate);
    }

    fn back_to_live(&mut self, now: Instant) {
        self.set_time(now, 1.0, false);
        if let Some(lab) = self.lab.as_mut() {
            lab.script.clear();
            lab.runs += 1;
            lab.scene = None;
            lab.hold_intro = None;
            lab.outlines = [false; 3];
        }
        if self.app().sandbox.is_some() {
            self.app().leave_sandbox();
            log::info!("back to the real player");
        }
        if let Some((size, covering)) = self.lab.as_mut().and_then(|l| l.shape.take()) {
            if covering != self.fullscreen {
                self.cover_screen(covering);
            }
            self.size_window(size);
        }
    }

    fn keep_shape(&mut self) {
        let covering = self.fullscreen;
        let Some(size) = self.window.as_ref().map(|w| w.inner_size().to_logical(w.scale_factor())) else { return };
        if let Some(lab) = self.lab.as_mut() {
            lab.shape.get_or_insert((size, covering));
        }
    }

    fn size_window(&mut self, size: LogicalSize<f64>) {
        if let Some(now) = self.window.as_ref().and_then(|w| w.request_inner_size(size)) {
            self.resized(now);
        }
    }

    fn cover_screen(&mut self, on: bool) {
        if on != self.fullscreen {
            self.toggle_fullscreen();
        }
        if let Some(window) = self.window.as_ref().filter(|_| !on) {
            window.set_fullscreen(None::<Fullscreen>);
        }
    }

    fn run_scene(&mut self, index: usize, now: Instant) {
        let Some(scene) = super::scenes::SCENES.get(index) else { return };
        log::info!("test scenario: {}, {}", scene.group.title(), scene.name);
        let Some(lab) = self.lab.as_mut() else { return };
        lab.script.clear();
        lab.runs += 1;
        lab.hold_intro = None;
        let pace = lab.time.rate().max(PAUSED);
        if scene.group.simulated() {
            if let Err(e) = self.app().enter_sandbox() {
                self.app().notify(e);
                return;
            }
            self.app().clear_stage();
            let mut replay = None;
            if let Some(s) = self.app().sandbox.as_mut() {
                replay = s.plans.reset().then_some(s.player.at);
                s.update_error = None;
                s.player.pace = pace;
            }
            if let Some(at) = replay {
                self.app().sim_song(at);
            }
            self.app().sim(|p| p.repair());
            if let Some(lab) = self.lab.as_mut() {
                lab.scene = Some(index);
            }
            self.ui.menu = None;
            self.ui.popover.open = false;
        }
        self.on_stage(now, scene.run);
    }

    fn on_stage(&mut self, now: Instant, job: impl FnOnce(&mut Stage)) {
        let (Some(core), Some(lab)) = (self.core.as_mut(), self.lab.as_mut()) else { return };
        let mut orders = Vec::new();
        job(&mut Stage {
            app: &mut core.app,
            orders: &mut orders,
            script: &mut lab.script,
            now,
        });
        core.app.dirty = true;
        for order in orders {
            self.follow_order(order, now);
        }
    }

    fn follow_order(&mut self, order: Order, now: Instant) {
        match order {
            Order::Intro { hold, tour } => {
                let scale = self.scale();
                let stretch = if tour { intro::TOUR_STRETCH } else { 1.0 };
                let shown = self.lab.as_ref().map_or(now, |l| l.time.at(now));
                let mut intro = intro::Intro::new(scale, stretch, !tour).starting(shown);
                intro.saw_player();
                self.intro = Some(intro);
                if let (Some(gpu), Some(r)) = (self.gpu.as_ref(), self.renderer.as_mut()) {
                    r.start_intro(gpu);
                }
                if let Some(lab) = self.lab.as_mut() {
                    lab.hold_intro = (!hold.is_zero()).then(|| now + hold);
                }
            }
            Order::Size(w, h) => {
                self.keep_shape();
                self.size_window(LogicalSize::new(w, h));
            }
            Order::Fullscreen(on) => {
                self.keep_shape();
                self.cover_screen(on);
            }
            Order::Menu => {
                if let Some((w, h)) = self.gpu.as_ref().map(|g| g.size()) {
                    let keep = self.cursor.replace((w as f32 * 0.5, h as f32 * 0.3));
                    self.open_menu();
                    self.cursor = keep;
                }
            }
            Order::Spawn(args) => self.spawn_widget(args),
            Order::StopSpawned => {
                let count = self.lab.as_mut().map_or(0, |l| l.stop_spawned());
                self.app().notify(if count == 0 { "No test widget is running" } else { "Stopped the test widget" });
            }
            Order::Work(work) => {
                let Some(run) = self.lab.as_ref().map(|l| l.runs) else { return };
                let proxy = self.proxy.clone();
                tokio::spawn(async move {
                    let _ = proxy.send_event(UserEvent::Lab(Act::Then(run, work.await)));
                });
            }
        }
    }

    fn spawn_widget(&mut self, args: &[&str]) {
        let Some(lab) = self.lab.as_mut() else { return };
        lab.stop_spawned();
        let started = std::env::current_exe().and_then(|exe| {
            let mut command = crate::tools::command(exe);
            command.args(widget_args(crate::config::relaunch_args())).arg("widget").args(args);
            #[cfg(target_os = "linux")]
            unsafe {
                use std::os::unix::process::CommandExt;
                command.pre_exec(|| {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                    Ok(())
                });
            }
            command.stdin(std::process::Stdio::null()).spawn()
        });
        let text = match started {
            Ok(child) => {
                lab.spawned.push(child);
                "Started the test widget".to_string()
            }
            Err(e) => format!("The widget could not start: {e}"),
        };
        self.app().notify(text);
    }

    fn look_up(&mut self) {
        let (registry, track) = self.app().live_lookup();
        let proxy = self.proxy.clone();
        let Some(track) = track else {
            self.app().notify("Your player isn't playing a song");
            return;
        };
        let rows: Vec<Lookup> = registry.providers.iter().map(|p| Lookup { provider: p.name(), state: LookupState::Waiting }).collect();
        if let Some(lab) = self.lab.as_mut() {
            lab.lookups = rows.clone();
        }
        let shared = std::sync::Arc::new(std::sync::Mutex::new(rows));
        for (i, provider) in registry.providers.into_iter().enumerate() {
            let (shared, proxy, q) = (shared.clone(), proxy.clone(), track.query());
            tokio::spawn(async move {
                let start = Instant::now();
                let answer = match provider.ready() {
                    Ok(()) => provider.lookup(&q).await.map_err(|e| e.to_string()),
                    Err(e) => Err(e),
                };
                let ms = start.elapsed().as_millis() as u64;
                let state = match answer {
                    Ok(Some((_, lyrics))) => LookupState::Found { what: format!("{}, {} lines", lyrics.kind.label(), lyrics.lines.len()), ms },
                    Ok(None) => LookupState::Nothing { ms },
                    Err(error) => LookupState::Failed { error, ms },
                };
                let rows = {
                    let mut rows = shared.lock().unwrap_or_else(|e| e.into_inner());
                    rows[i].state = state;
                    rows.clone()
                };
                let _ = proxy.send_event(UserEvent::Lab(Act::Lookup(rows)));
            });
        }
    }

    pub(in crate::desktop) fn lab_tick(&mut self, now: Instant) -> Option<Instant> {
        let jobs = self.lab.as_mut()?.script.take(now);
        let run = self.lab.as_ref()?.runs;
        for job in jobs {
            if self.lab.as_ref().is_some_and(|l| l.runs == run) {
                self.on_stage(now, job);
            }
        }
        let lab = self.lab.as_ref()?;
        let next = |lab: &Lab| {
            let feed = lab.opened.as_ref().map(|_| lab.fed.map_or(now, |at| at + lab.page.feed_every()));
            [feed, lab.script.due()].into_iter().flatten().min()
        };
        let due = lab.opened.is_some() && lab.fed.is_none_or(|at| now.saturating_duration_since(at) >= lab.page.feed_every());
        if due {
            let feed = self.lab_feed(now);
            let lab = self.lab.as_mut()?;
            lab.fed = Some(now);
            if let Some(opened) = lab.opened.as_ref() {
                let _ = opened.tx.send(Input::Feed(Box::new(feed)));
            }
        }
        self.lab.as_ref().and_then(|lab| next(lab))
    }

    fn lab_feed(&mut self, now: Instant) -> Feed {
        let page = self.lab.as_ref().map_or(Page::Log, |l| l.page);
        let facts = if page == Page::Inspector { self.lab_facts(now) } else { Vec::new() };
        let report = if page == Page::Report { self.lab_report(now) } else { String::new() };
        let accent = crate::desktop::ui::Ink::of(self.app()).accent;
        let app = self.app();
        let playing = Playing {
            title: app.track.as_ref().map(|t| t.title.clone()).unwrap_or_default(),
            playing: app.clock.is_playing(),
            position: app.position(now),
            length: app.clock.duration.unwrap_or(0.0),
        };
        let sandbox = app.sandbox.is_some();
        let speed = app.sandbox.as_ref().map_or(1.0, |s| s.player.speed);
        let lab = self.lab.as_mut().expect("lab");
        Feed {
            accent,
            sandbox,
            scene: lab.scene,
            live: !sandbox && lab.time.normal() && lab.outlines == [false; 3],
            playing,
            speed,
            pace: lab.time.pace,
            frozen: lab.time.paused,
            outlines: lab.outlines,
            frames: std::mem::take(&mut lab.frames),
            drawing: lab.drawing.clone(),
            facts,
            lookups: lab.lookups.clone(),
            report,
        }
    }

    fn lab_facts(&mut self, now: Instant) -> Vec<Facts> {
        let staged = self.staged(now);
        let intro = match self.intro.as_ref() {
            Some(i) if i.hides_content(staged) => "waiting".to_string(),
            Some(i) => format!("revealing, {:.0}%", i.revealed(staged) * 100.0),
            None => "done".to_string(),
        };
        let cover = format!("{:?}", self.artwork.animated.availability());
        let clip = self.artwork.animated.active().map_or("none".to_string(), |(aspect, _)| format!("playing, aspect {aspect:.2}"));
        let (focused, fullscreen, occluded) = (self.focused, self.fullscreen, self.occluded);
        let (animating, busy, scrolling) = (self.animating, self.ui.motion.busy, self.ui.scroll.busy);
        let due = self.ui.last_item;
        let hits = self.ui.hits.len();
        let app = self.app();
        let yes = |b: bool| if b { "yes" } else { "no" }.to_string();
        let t = app.song_time(now);
        let mut out = Vec::new();

        let mut rows = Vec::new();
        match app.snapshot.as_ref() {
            Some(s) => {
                rows.push(("Name", s.player.display_name()));
                rows.push(("Status", format!("{:?}", s.status)));
                rows.push(("Rate", format!("{:.3}", s.rate)));
                rows.push(("Last report", format!("{:.3} s, {} ms ago", s.position, now.saturating_duration_since(s.sampled_at).as_millis())));
                let caps = [(s.caps.can_control, "control"), (s.caps.can_seek, "seek"), (s.caps.can_go_next, "next"), (s.caps.can_go_previous, "previous")];
                rows.push(("Can", caps.iter().filter(|c| c.0).map(|c| c.1).collect::<Vec<_>>().join(", ")));
                rows.push(("Volume", s.volume.map_or("not reported".into(), |v| format!("{:.0}%", v * 100.0))));
            }
            None => rows.push(("Name", "no player".into())),
        }
        rows.push(("Players", app.players.len().to_string()));
        rows.push(("Error", app.player_error.clone().unwrap_or_else(|| "none".into())));
        out.push(Facts { title: "Player", rows });

        let (position, offset) = (app.position(now), app.cfg.sync.offset_ms + app.track_offset_ms());
        out.push(Facts {
            title: "Timing",
            rows: vec![
                ("Position", format!("{position:.3} s")),
                ("Lyrics time", format!("{t:.3} s")),
                ("Length", app.clock.duration.map_or("unknown".into(), |d| format!("{d:.3} s"))),
                ("Offset", format!("{offset} ms")),
                ("Smoothing", format!("{:.0} ms", ((t - position) * 1000.0 - offset as f64).abs())),
                ("Playing", yes(app.clock.is_playing())),
            ],
        });

        let mut rows = Vec::new();
        let name = match &app.lyrics {
            LyricsState::NoPlayer => "no player".to_string(),
            LyricsState::NoTrack => "no song".to_string(),
            LyricsState::Unsupported(what) => format!("not for: {what}"),
            LyricsState::Waiting => "waiting to search".to_string(),
            LyricsState::Loading => "searching".to_string(),
            LyricsState::NotFound => "not found".to_string(),
            LyricsState::Ready { resolution, prepared, .. } => {
                rows.push(("Kind", prepared.lyrics.kind.label().to_string()));
                rows.push(("Provider", crate::providers::provider_name(&resolution.candidate.provider).to_string()));
                rows.push(("Manual pick",yes(resolution.manual)));
                rows.push(("Lines", prepared.lyrics.lines.len().to_string()));
                let pauses = prepared.items.iter().filter(|i| matches!(i.kind, ItemKind::Interlude { .. })).count();
                rows.push(("Interludes", pauses.to_string()));
                "ready".to_string()
            }
        };
        rows.insert(0, ("State", name));
        out.push(Facts { title: "Lyrics", rows });

        let mut rows = vec![
            ("Mode", if app.follow.manual { "by hand" } else { "follows the song" }.to_string()),
            ("Animation", format!("staggered {}, smooth {}", yes(app.cfg.scroll.staggered), yes(app.cfg.scroll.smooth))),
            ("Offset", format!("{:.2} rows", app.frame.base)),
            ("View", format!("{:.1} of {:.1} rows", app.frame.viewport, app.frame.total)),
            ("Lead", format!("{} ms", app.cfg.scroll.lead_ms)),
        ];
        if let Some((prepared, _)) = app.prepared() {
            let name = |i: usize| match prepared.items.get(i).map(|it| it.kind) {
                Some(ItemKind::Line(l)) => format!("line {}: {}", l + 1, prepared.lyrics.lines.get(l).map(|l| l.lead.text()).unwrap_or_default()),
                Some(ItemKind::Interlude { start, end }) => format!("interlude, {start:.1} to {end:.1} s"),
                None => "none".to_string(),
            };
            let target = app.frame.target;
            rows.push(("Scrolls to", target.map_or("none".to_string(), name)));
            rows.push(("Passes", due.filter(|d| target.is_some_and(|t| t > *d)).map_or("nothing".to_string(), name)));
            rows.push(("Held back", format!("{:.0} ms", app.follow.held * 1000.0)));
            let active: Vec<usize> = prepared.items.iter().enumerate().filter(|(_, i)| state(t, i.start, i.end) == State::Active).map(|(i, _)| i).collect();
            rows.push(("Active lines", active.len().to_string()));
            for i in active.into_iter().take(4) {
                let item = prepared.items[i];
                rows.push(("", format!("{}  ({:.2} to {:.2} s)", name(i), item.start, item.end)));
            }
        }
        out.push(Facts { title: "Scrolling", rows });

        let overlay = match &app.overlay {
            crate::app::Overlay::None => "none",
            crate::app::Overlay::Help => "help",
            crate::app::Overlay::Settings(_) => "settings",
            crate::app::Overlay::Players { .. } => "players",
            crate::app::Overlay::Syncs(_) => "syncs",
            crate::app::Overlay::Library(_) => "library",
            crate::app::Overlay::Covers(_) => "animated artwork",
            crate::app::Overlay::Update(_) => "update",
        };
        let tour = app.guide.as_ref().map_or("not running".to_string(), |g| if g.step == Step::Welcome { "Welcome".into() } else { g.step.title().to_string() });
        out.push(Facts {
            title: "Window",
            rows: vec![
                ("Dialog", overlay.to_string()),
                ("Tour", tour),
                ("Intro", intro),
                ("Message", app.toast.as_ref().map_or("none".into(), |t| t.0.clone())),
                ("Click areas", hits.to_string()),
                ("Focused", yes(focused)),
                ("Fullscreen", yes(fullscreen)),
                ("Covered", yes(occluded)),
            ],
        });
        out.push(Facts {
            title: "Animations",
            rows: vec![
                ("Drawing", yes(animating)),
                ("Controls", yes(busy)),
                ("Lists", yes(scrolling)),
                ("Lyrics", yes(app.frame.animating)),
                ("Style", format!("{:?}", app.cfg.appearance.style)),
                ("Speed", format!("{:.2}", app.cfg.desktop.animation_speed)),
            ],
        });
        out.push(Facts {
            title: "Artwork",
            rows: vec![
                ("Cover", match (&app.artwork, &app.art_loading) {
                    (_, Some(_)) => "loading".into(),
                    (Some(a), None) => format!("{} × {}", a.image.width(), a.image.height()),
                    (None, None) => "none".into(),
                }),
                ("Animated", cover),
                ("Video", clip),
            ],
        });
        out.push(Facts {
            title: "Updates",
            rows: vec![("State", app.update.value()), ("This copy", crate::origin::current().name().to_string())],
        });
        out
    }

    fn lab_report(&mut self, now: Instant) -> String {
        let facts = self.lab_facts(now);
        let drawing = self.lab.as_ref().map(|l| l.drawing.clone()).unwrap_or_default();
        report::write(&self.app().cfg, &facts, &drawing)
    }
}
