use clap::Args;

use super::{LaunchArgs, non_empty};

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Settings for this widget (never saved)")]
pub struct Session {
    #[arg(
        long = "set",
        value_name = "KEY=VALUE",
        allow_hyphen_values = true,
        help = "Change a setting just for this widget, e.g. --set appearance.style=flow (see rhylo settings list); repeat it for more"
    )]
    pub set: Vec<String>,
    #[arg(long, value_name = "rise|flow", help = "Use this animation style")]
    pub style: Option<String>,
    #[arg(long, value_name = "rhylo|spicy-lyrics", help = "Use this look preset")]
    pub preset: Option<String>,
    #[arg(long, value_name = "NAME", value_parser = non_empty, help = "Only follow this player: a process name, MPRIS bus name or player identity")]
    pub player: Option<String>,
    #[arg(long, value_name = "MS", allow_negative_numbers = true, help = "Use this global sync offset in milliseconds; positive shows lines earlier")]
    pub offset: Option<i64>,
}

impl Session {
    pub fn launch(&mut self) -> LaunchArgs {
        LaunchArgs {
            set: std::mem::take(&mut self.set),
            style: self.style.take(),
            preset: self.preset.take(),
            player: self.player.take(),
            offset: self.offset.take(),
            ..LaunchArgs::default()
        }
    }
}

#[derive(Args, Debug, Default)]
pub struct WidgetArgs {
    #[command(flatten)]
    pub session: Session,
    #[command(flatten)]
    pub whole: Whole,
    #[command(flatten)]
    pub parts: Parts,
    #[command(flatten)]
    pub placement: Placement,
    #[command(flatten)]
    pub layout: Layout,
    #[command(flatten)]
    pub font: Font,
    #[command(flatten)]
    pub color: Colour,
    #[command(flatten)]
    pub background: Backdrop,
    #[command(flatten)]
    pub idle: Idle,
    #[command(flatten)]
    pub clip: Clip,
    #[command(flatten)]
    pub ndi: Ndi,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Fullscreen")]
pub struct Whole {
    #[arg(long, help = "Show Rhylo's whole fullscreen view: covers the monitor on the overlay layer, with the scenery behind and every part following the app's settings. Any other flag still wins, e.g. --layer background or --volume off")]
    pub full: bool,
    #[arg(
        long,
        value_name = "all|parts|off",
        num_args = 0..=1,
        default_missing_value = "all",
        help = "Let the mouse control playback: all takes every click on the widget, parts only takes clicks on the buttons, bars and lyrics and lets the rest through [default: off]"
    )]
    pub interactive: Option<String>,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Parts (on, off, or auto to follow the app's settings; just the flag means on)")]
pub struct Parts {
    #[arg(long, value_name = "on|off|auto", num_args = 0..=1, default_missing_value = "on", help = "The album cover [default: off, auto with --full]")]
    pub cover: Option<String>,
    #[arg(long, value_name = "on|off|auto", num_args = 0..=1, default_missing_value = "on", help = "Play the cover's animated artwork when there is one; needs ffmpeg and the cover [default: auto]")]
    pub animated_cover: Option<String>,
    #[arg(long, value_name = "on|off|auto", num_args = 0..=1, default_missing_value = "on", help = "The song's title and artists [default: off, auto with --full]")]
    pub title: Option<String>,
    #[arg(long, value_name = "on|off|auto", num_args = 0..=1, default_missing_value = "on", help = "Where the lyrics come from, next to the title; off moves it under the lyrics [default: auto]")]
    pub source: Option<String>,
    #[arg(long, value_name = "on|off|auto", num_args = 0..=1, default_missing_value = "on", help = "The progress bar and times [default: off, auto with --full]")]
    pub progress: Option<String>,
    #[arg(long, value_name = "on|off|auto", num_args = 0..=1, default_missing_value = "on", help = "The previous, play and next buttons [default: off, auto with --full]")]
    pub buttons: Option<String>,
    #[arg(long, value_name = "on|off|auto", num_args = 0..=1, default_missing_value = "on", help = "The shuffle and repeat buttons, in the side by side layout; auto shows them with the other buttons [default: auto]")]
    pub modes: Option<String>,
    #[arg(long, value_name = "on|off|auto", num_args = 0..=1, default_missing_value = "on", help = "The volume slider, when the player has a volume and there is room [default: off, auto with --full]")]
    pub volume: Option<String>,
    #[arg(long, value_name = "on|off|auto", num_args = 0..=1, default_missing_value = "on", help = "The lyrics; off leaves a now playing card [default: on]")]
    pub lyrics: Option<String>,
    #[arg(long, value_name = "on|off|auto", num_args = 0..=1, default_missing_value = "on", help = "Messages such as “Looking for lyrics” or “Nothing is playing” [default: off, auto with --full]")]
    pub messages: Option<String>,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Placement")]
pub struct Placement {
    #[arg(long, value_name = "NAME", help = "Name this widget so several can run at once; it picks the socket ($XDG_RUNTIME_DIR/rhylo/widget-NAME.sock) and the layer namespace (rhylo-widget-NAME) [default: default]")]
    pub name: Option<String>,
    #[arg(long, value_name = "OUTPUT", help = "Show the widget on this monitor, e.g. DP-1; it waits for the monitor and comes back when it is plugged in again [default: the compositor picks]")]
    pub output: Option<String>,
    #[arg(long, value_name = "background|bottom|top|overlay", help = "Layer-shell layer to sit on: background and bottom stay under windows, top and overlay above them [default: top]")]
    pub layer: Option<String>,
    #[arg(long, value_name = "EDGES", help = "Screen edges to stick to, comma separated from top, bottom, left, right, or all or none for the middle [default: bottom]")]
    pub anchor: Option<String>,
    #[arg(long, value_name = "PX", allow_negative_numbers = true, help = "Gap to the anchored edges in pixels: ALL, VERTICAL,HORIZONTAL or TOP,RIGHT,BOTTOM,LEFT [default: 0,0,48,0]")]
    pub margin: Option<String>,
    #[arg(long, value_name = "WxH", help = "Size of the widget's canvas in pixels; 0 stretches between two opposite anchors. Lyrics are drawn and clipped inside it, it never moves [default: 900x200]")]
    pub size: Option<String>,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Layout")]
pub struct Layout {
    #[arg(long, value_name = "N", help = "Show at most this many lines around the current one; 1 makes a single-line karaoke strip, 0 fills the widget [default: 0]")]
    pub lines: Option<String>,
    #[arg(long, value_name = "0..1|auto", help = "Where the current line sits, from 0 (top) to 1 (bottom); auto is the app's spot [default: 0.5, auto with --full]")]
    pub focus: Option<String>,
    #[arg(long, value_name = "left|center|right", help = "Line up the lyrics on this side [default: the app's alignment]")]
    pub align: Option<String>,
    #[arg(long, value_name = "PX|auto", help = "Space between the widget's edges and the lyrics in pixels; auto is the app's own margin [default: 16, auto with --full]")]
    pub padding: Option<String>,
    #[arg(long, value_name = "EDGES", help = "Soft gradient on these edges of the lyrics area so lines don't appear out of nowhere, like in the app: top, bottom, top,bottom, all or none [default: top,bottom]")]
    pub inner_fade: Option<String>,
    #[arg(long, value_name = "PX|auto", help = "How far the inner fade reaches in pixels; auto matches the app (14% of the lyrics area, at most 110), or half the gap between lines with --lines [default: auto]")]
    pub inner_fade_size: Option<String>,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Font")]
pub struct Font {
    #[arg(long, value_name = "FAMILY", help = "Font family for the lyrics [default: the app's lyrics font]")]
    pub font: Option<String>,
    #[arg(long, value_name = "WEIGHT", help = "Font weight, 100 to 900 or thin, light, regular, medium, semibold, bold, extrabold, black [default: the app's]")]
    pub font_weight: Option<String>,
    #[arg(long, value_name = "PX", help = "Font size in pixels, 6 to 400; unlike the app's text size it does not follow the window [default: the app's text size]")]
    pub font_size: Option<String>,
    #[arg(long, value_name = "MULTIPLE", help = "Line height as a multiple of the font size, 0.6 to 4 [default: the style's own]")]
    pub line_height: Option<String>,
    #[arg(long, value_name = "EM", allow_negative_numbers = true, help = "Extra space between letters in em, -0.2 to 1 [default: 0]")]
    pub letter_spacing: Option<String>,
    #[arg(long, help = "Slant the lyrics")]
    pub italic: bool,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Colour")]
pub struct Colour {
    #[arg(long, value_name = "album|theme|#HEX", help = "Lyrics colour: album takes it from the cover, theme is the app's text colour, or give #rgb, #rrggbb [default: theme]")]
    pub color: Option<String>,
    #[arg(long, value_name = "album|theme|#HEX", help = "Colour of the words being sung [default: the lyrics colour]")]
    pub highlight_color: Option<String>,
    #[arg(long, value_name = "0..1", help = "Multiply the opacity of everything that isn't being sung [default: 1]")]
    pub inactive_opacity: Option<String>,
    #[arg(long, value_name = "0..1", help = "Soft dark shadow under the text so it stays readable over busy wallpapers, 0 for none [default: 0]")]
    pub shadow: Option<String>,
    #[arg(long, value_name = "PX", help = "Dark outline this many pixels wide around the text, 0 to 6, 0 for none [default: 0]")]
    pub outline: Option<String>,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Background")]
pub struct Backdrop {
    #[arg(long, value_name = "none|solid|scenery", help = "What is drawn behind the lyrics: nothing, a solid colour or the app's album-coloured scenery [default: none]")]
    pub background: Option<String>,
    #[arg(long, value_name = "#HEX", help = "Colour of the solid background, #rgb, #rrggbb or #rrggbbaa [default: #0f0f14b8]")]
    pub background_color: Option<String>,
    #[arg(long, value_name = "0..1", help = "Opacity of the background, the lyrics stay fully visible [default: 1]")]
    pub opacity: Option<String>,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Idle")]
pub struct Idle {
    #[arg(long, help = "Fade the widget out while playback is paused or there are no lyrics")]
    pub hide_when_idle: bool,
    #[arg(long, value_name = "TEXT", help = "Show this text when there are no lyrics, e.g. ♪ [default: nothing]")]
    pub idle_text: Option<String>,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Clip")]
pub struct Clip {
    #[arg(long, value_name = "X,Y,W,H", allow_negative_numbers = true, help = "Only draw inside this rectangle of the canvas, in pixels; the socket's geometry command changes it live [default: the whole canvas]")]
    pub clip: Option<String>,
    #[arg(long, value_name = "PX", help = "Round the clip rectangle's corners by this radius in pixels [default: 0]")]
    pub clip_radius: Option<String>,
    #[arg(long, value_name = "EDGES", help = "Feather these edges of the clip so lines fade out as they scroll away, comma separated from top, bottom, left, right, or all or none [default: none]")]
    pub fade_edges: Option<String>,
    #[arg(long, value_name = "PX", help = "How far the feathered edges reach in pixels [default: 24]")]
    pub fade_size: Option<String>,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "NDI")]
pub struct Ndi {
    #[arg(
        long,
        value_name = "SOURCE",
        num_args = 0..=1,
        default_missing_value = "on",
        help = "Stream the widget as an NDI source instead of showing it on screen; needs the NDI runtime (libndi) but no Wayland session. Placement options are ignored [default source name: Rhylo, or Rhylo NAME with --name]"
    )]
    pub ndi: Option<String>,
    #[arg(long, value_name = "FPS", help = "Frames per second sent while a song plays, 1 to 240; about 1 frame a second while it is paused or no receiver is connected [default: 60]")]
    pub ndi_fps: Option<String>,
    #[arg(long, value_name = "MULTIPLE", help = "Stream at this multiple of --size, 0.25 to 4, like a display scale: 2 sends a 900x200 widget as 1800x400 with everything twice as big [default: 1]")]
    pub ndi_scale: Option<String>,
    #[arg(
        long,
        value_name = "on|off",
        num_args = 0..=1,
        default_missing_value = "on",
        help = "Show a live overview of the stream when started in a terminal: frame rate, receivers, system usage, the song and its lyrics. q stops the widget, r resets the counters. Pipes, services and background jobs never show it [default: on]"
    )]
    pub ndi_overview: Option<String>,
}

#[cfg(not(windows))]
impl WidgetArgs {
    pub fn options(&self) -> Result<crate::widget::Options, String> {
        let mut out = crate::widget::Options::default();
        for (name, value) in self.pairs() {
            out.set(name, &value)?;
        }
        match out.placement_error() {
            Some(e) => Err(e),
            None => Ok(out),
        }
    }

    fn pairs(&self) -> Vec<(&'static str, String)> {
        let (p, l, f, c, b, i, k, n) = (&self.placement, &self.layout, &self.font, &self.color, &self.background, &self.idle, &self.clip, &self.ndi);
        let on = |flag: bool| flag.then(|| "on".to_string());
        let s = &self.parts;
        [
            ("full", on(self.whole.full)),
            ("interactive", self.whole.interactive.clone()),
            ("cover", s.cover.clone()),
            ("animated-cover", s.animated_cover.clone()),
            ("title", s.title.clone()),
            ("source", s.source.clone()),
            ("progress", s.progress.clone()),
            ("buttons", s.buttons.clone()),
            ("modes", s.modes.clone()),
            ("volume", s.volume.clone()),
            ("lyrics", s.lyrics.clone()),
            ("messages", s.messages.clone()),
            ("name", p.name.clone()),
            ("output", p.output.clone()),
            ("layer", p.layer.clone()),
            ("anchor", p.anchor.clone()),
            ("margin", p.margin.clone()),
            ("size", p.size.clone()),
            ("lines", l.lines.clone()),
            ("focus", l.focus.clone()),
            ("align", l.align.clone()),
            ("padding", l.padding.clone()),
            ("inner-fade", l.inner_fade.clone()),
            ("inner-fade-size", l.inner_fade_size.clone()),
            ("font", f.font.clone()),
            ("font-weight", f.font_weight.clone()),
            ("font-size", f.font_size.clone()),
            ("line-height", f.line_height.clone()),
            ("letter-spacing", f.letter_spacing.clone()),
            ("italic", on(f.italic)),
            ("color", c.color.clone()),
            ("highlight-color", c.highlight_color.clone()),
            ("inactive-opacity", c.inactive_opacity.clone()),
            ("shadow", c.shadow.clone()),
            ("outline", c.outline.clone()),
            ("background", b.background.clone()),
            ("background-color", b.background_color.clone()),
            ("opacity", b.opacity.clone()),
            ("hide-when-idle", on(i.hide_when_idle)),
            ("idle-text", i.idle_text.clone()),
            ("clip", k.clip.clone()),
            ("clip-radius", k.clip_radius.clone()),
            ("fade-edges", k.fade_edges.clone()),
            ("fade-size", k.fade_size.clone()),
            ("ndi", n.ndi.clone()),
            ("ndi-fps", n.ndi_fps.clone()),
            ("ndi-scale", n.ndi_scale.clone()),
            ("ndi-overview", n.ndi_overview.clone()),
        ]
        .into_iter()
        .filter_map(|(n, v)| v.map(|v| (n, v)))
        .collect()
    }
}
