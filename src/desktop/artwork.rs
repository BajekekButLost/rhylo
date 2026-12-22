use std::time::{Duration, Instant};

use super::animated::{Animated, Wake};
use super::gpu::Gpu;
use super::logo;
use super::renderer::Renderer;
use super::scenery::{self, Scenery};
use super::ui::Art;
use crate::anim::Rgb;
use crate::app::App;
use crate::covers::player::Frame;

const VIDEO_COLORS_EVERY: Duration = Duration::from_millis(450);

pub struct Artwork {
    pub animated: Animated,
    pub lightness: Option<f32>,
    pub tint: Option<logo::Tint>,
    url: Option<String>,
    changed: bool,
    shown_key: Option<String>,
    still_colors: [(Rgb, f32); 6],
    video_colors: Option<Instant>,
}

pub struct Stage<'a> {
    pub app: &'a App,
    pub art: &'a mut Art,
    pub scenery: &'a mut Scenery,
    pub gpu: Option<&'a Gpu>,
    pub renderer: Option<&'a mut Renderer>,
    pub now: Instant,
}

impl Artwork {
    pub fn new(wake: Wake, client: reqwest::Client) -> Self {
        Self {
            animated: Animated::new(wake, client),
            lightness: None,
            tint: None,
            url: None,
            changed: false,
            shown_key: None,
            still_colors: scenery::RHYLO.map(|c| (c, 1.0 / 6.0)),
            video_colors: None,
        }
    }

    pub fn forget(&mut self) {
        self.animated.stop();
        self.url = None;
        self.shown_key = None;
    }

    pub fn settled(&self, app: &App) -> bool {
        app.art_loading.is_none() && app.artwork.as_ref().map(|a| &a.url) == self.url.as_ref()
    }

    pub fn sync_still(&mut self, stage: &mut Stage) -> bool {
        let art = stage.app.artwork.as_ref();
        if art.map(|a| &a.url) == self.url.as_ref() {
            return false;
        }
        if art.is_some() && self.animated.holding(stage.now) {
            return true;
        }
        self.changed = true;
        self.url = art.map(|a| a.url.clone());
        let look = art.map(|a| &a.look);
        self.lightness = look.and_then(|l| l.lightness);
        let slot = stage.art.change(look.is_some());
        if let (Some(gpu), Some(r), Some(look)) = (stage.gpu, stage.renderer.as_deref_mut(), look) {
            r.set_cover(gpu, &look.texture, slot);
        }
        let colors = look.map_or_else(|| scenery::RHYLO.map(|c| (c, 1.0 / 6.0)), |l| l.colors);
        self.still_colors = colors;
        self.video_colors = None;
        self.tint = look.is_some().then(|| logo::Tint::from_palette(&colors));
        stage.scenery.set_palette(self.url.clone(), colors);
        false
    }

    pub fn sync_video(&mut self, stage: &mut Stage, hidden: bool) -> Option<logo::Tint> {
        let changed = std::mem::take(&mut self.changed);
        let settled = self.settled(stage.app);
        let key = self.animated.key().map(str::to_string);
        match self.animated.active() {
            Some((aspect, source)) if settled && key.is_some() => {
                let instant = changed || hidden || self.animated.within_grace(stage.now) || self.shown_key == key;
                let slot = stage.art.show_clip(aspect, instant, source)?;
                self.shown_key = key;
                let frame = self.animated.frame()?;
                if let (Some(gpu), Some(r)) = (stage.gpu, stage.renderer.as_deref_mut()) {
                    r.set_video(gpu, slot, &frame);
                }
                let tint = self.follow_video(&frame, stage);
                self.animated.recycle(frame.data);
                tint
            }
            _ if key.is_some() && self.animated.gated() => {
                stage.art.fade_clip();
                self.shown_key = None;
                self.release_video_colors(stage.scenery)
            }
            _ if key.is_none() || (settled && !self.animated.resolving()) => {
                if key.is_some() {
                    stage.art.fade_clip();
                } else {
                    stage.art.hide_clip();
                    self.shown_key = None;
                }
                self.release_video_colors(stage.scenery)
            }
            _ => None,
        }
    }

    fn follow_video(&mut self, frame: &Frame, stage: &mut Stage) -> Option<logo::Tint> {
        if self.video_colors.is_some_and(|at| stage.now.duration_since(at) < VIDEO_COLORS_EVERY) {
            return None;
        }
        let colors = scenery::extract_frame(frame, &stage.scenery.palette())?;
        stage.scenery.follow(colors);
        self.video_colors = Some(stage.now);
        Some(logo::Tint::from_palette(&colors))
    }

    fn release_video_colors(&mut self, scenery: &mut Scenery) -> Option<logo::Tint> {
        self.video_colors.take()?;
        scenery.follow(self.still_colors);
        self.tint
    }
}
