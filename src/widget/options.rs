use std::collections::BTreeSet;

use crate::anim::Rgb;
use crate::render::TextAlign;
use crate::setting_keys::parse_bool;

pub const NAMES: &[&str] = &[
    "name",
    "output",
    "layer",
    "anchor",
    "margin",
    "size",
    "lines",
    "focus",
    "align",
    "padding",
    "inner-fade",
    "inner-fade-size",
    "font",
    "font-weight",
    "font-size",
    "line-height",
    "letter-spacing",
    "italic",
    "color",
    "highlight-color",
    "inactive-opacity",
    "shadow",
    "outline",
    "background",
    "background-color",
    "opacity",
    "hide-when-idle",
    "idle-text",
    "clip",
    "clip-radius",
    "fade-edges",
    "fade-size",
    "ndi",
    "ndi-fps",
    "ndi-scale",
    "ndi-overview",
    "full",
    "interactive",
    "cover",
    "animated-cover",
    "title",
    "source",
    "progress",
    "buttons",
    "modes",
    "volume",
    "lyrics",
    "messages",
];

const NDI_FULL_SIZE: (u32, u32) = (1920, 1080);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    Off,
    On,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Cover,
    AnimatedCover,
    Title,
    Source,
    Progress,
    Buttons,
    Modes,
    Volume,
    Lyrics,
    Messages,
}

impl Part {
    pub const ALL: &[Part] = &[
        Part::Cover,
        Part::AnimatedCover,
        Part::Title,
        Part::Source,
        Part::Progress,
        Part::Buttons,
        Part::Modes,
        Part::Volume,
        Part::Lyrics,
        Part::Messages,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Part::Cover => "cover",
            Part::AnimatedCover => "animated-cover",
            Part::Title => "title",
            Part::Source => "source",
            Part::Progress => "progress",
            Part::Buttons => "buttons",
            Part::Modes => "modes",
            Part::Volume => "volume",
            Part::Lyrics => "lyrics",
            Part::Messages => "messages",
        }
    }

    fn named(name: &str) -> Option<Part> {
        Self::ALL.iter().find(|p| p.name() == name).copied()
    }

    fn preset(self, full: bool) -> Show {
        match self {
            _ if full => Show::Auto,
            Part::AnimatedCover => Show::Auto,
            Part::Source => Show::Auto,
            Part::Modes => Show::Auto,
            Part::Lyrics => Show::On,
            _ => Show::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Off,
    Parts,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Background,
    Bottom,
    Top,
    Overlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edges {
    pub top: bool,
    pub bottom: bool,
    pub left: bool,
    pub right: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ink {
    Theme,
    Album,
    Fixed(Rgb),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    None,
    Solid,
    Scenery,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub name: String,
    pub output: Option<String>,
    pub layer: Layer,
    pub anchor: Edges,
    pub margin: [i32; 4],
    pub size: (u32, u32),
    pub lines: u16,
    pub focus: Option<f32>,
    pub align: Option<TextAlign>,
    pub padding: Option<f32>,
    pub inner_fade: [bool; 2],
    pub inner_fade_size: Option<f32>,
    pub font: Option<String>,
    pub font_weight: Option<u16>,
    pub font_size: Option<f32>,
    pub line_height: Option<f32>,
    pub letter_spacing: f32,
    pub italic: bool,
    pub color: Ink,
    pub highlight: Option<Ink>,
    pub inactive_opacity: f32,
    pub shadow: f32,
    pub outline: f32,
    pub background: Fill,
    pub background_color: [f32; 4],
    pub opacity: f32,
    pub hide_when_idle: bool,
    pub idle_text: Option<String>,
    pub clip: Option<[f32; 4]>,
    pub clip_radius: f32,
    pub fade_edges: [bool; 4],
    pub fade_size: f32,
    pub ndi: Option<String>,
    pub ndi_fps: f32,
    pub ndi_scale: f32,
    pub ndi_overview: bool,
    pub full: bool,
    pub interactive: Input,
    parts: Vec<Show>,
    given: BTreeSet<&'static str>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            name: "default".into(),
            output: None,
            layer: Layer::Top,
            anchor: Edges { bottom: true, ..Edges::default() },
            margin: [0, 0, 48, 0],
            size: (900, 200),
            lines: 0,
            focus: Some(0.5),
            align: None,
            padding: Some(16.0),
            inner_fade: [true, true],
            inner_fade_size: None,
            font: None,
            font_weight: None,
            font_size: None,
            line_height: None,
            letter_spacing: 0.0,
            italic: false,
            color: Ink::Theme,
            highlight: None,
            inactive_opacity: 1.0,
            shadow: 0.0,
            outline: 0.0,
            background: Fill::None,
            background_color: [15.0 / 255.0, 15.0 / 255.0, 20.0 / 255.0, 184.0 / 255.0],
            opacity: 1.0,
            hide_when_idle: false,
            idle_text: None,
            clip: None,
            clip_radius: 0.0,
            fade_edges: [false; 4],
            fade_size: 24.0,
            ndi: None,
            ndi_fps: 60.0,
            ndi_scale: 1.0,
            ndi_overview: true,
            full: false,
            interactive: Input::Off,
            parts: Part::ALL.iter().map(|p| p.preset(false)).collect(),
            given: BTreeSet::new(),
        }
    }
}

fn number(flag: &str, value: &str, lo: f32, hi: f32, what: &str) -> Result<f32, String> {
    match value.trim().parse::<f32>() {
        Ok(v) if v.is_finite() && (lo..=hi).contains(&v) => Ok(v),
        _ => Err(format!("--{flag} needs {what} from {} to {}, not “{value}”", trim(lo), trim(hi))),
    }
}

fn trim(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn switch(flag: &str, value: &str) -> Result<bool, String> {
    parse_bool(value).ok_or_else(|| format!("--{flag} needs on or off, not “{value}”"))
}

fn one_of<'a>(flag: &str, value: &str, options: &[&'a str]) -> Result<&'a str, String> {
    let want = value.trim().to_lowercase();
    options
        .iter()
        .find(|o| **o == want)
        .copied()
        .ok_or_else(|| format!("--{flag} needs one of {}, not “{value}”", options.join(", ")))
}

pub fn color(flag: &str, value: &str) -> Result<[f32; 4], String> {
    let bad = || format!("--{flag} needs a colour like #rgb, #rrggbb or #rrggbbaa, not “{value}”");
    let hex = value.trim().strip_prefix('#').ok_or_else(bad)?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let digits: Vec<u8> = hex.chars().map(|c| c.to_digit(16).unwrap_or(0) as u8).collect();
    let bytes: Vec<u8> = match digits.len() {
        3 | 4 => digits.iter().map(|d| d * 17).collect(),
        6 | 8 => digits.chunks(2).map(|p| p[0] * 16 + p[1]).collect(),
        _ => return Err(bad()),
    };
    let a = bytes.get(3).copied().unwrap_or(255);
    Ok([bytes[0] as f32 / 255.0, bytes[1] as f32 / 255.0, bytes[2] as f32 / 255.0, a as f32 / 255.0])
}

fn ink(flag: &str, value: &str) -> Result<Ink, String> {
    match value.trim().to_lowercase().as_str() {
        "theme" => Ok(Ink::Theme),
        "album" => Ok(Ink::Album),
        _ if value.trim().starts_with('#') => {
            let c = color(flag, value)?;
            Ok(Ink::Fixed(Rgb::new(c[0], c[1], c[2])))
        }
        _ => Err(format!("--{flag} needs album, theme or a colour like #ffd479, not “{value}”")),
    }
}

fn edges(flag: &str, value: &str) -> Result<Edges, String> {
    let mut e = Edges::default();
    let v = value.trim().to_lowercase();
    if v == "none" || v == "center" {
        return Ok(e);
    }
    for part in v.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match part {
            "top" => e.top = true,
            "bottom" => e.bottom = true,
            "left" => e.left = true,
            "right" => e.right = true,
            "all" => e = Edges { top: true, bottom: true, left: true, right: true },
            _ => return Err(format!("--{flag} needs edges from top, bottom, left, right (comma separated), all or none, not “{value}”")),
        }
    }
    Ok(e)
}

fn numbers(flag: &str, value: &str, what: &str) -> Result<Vec<f32>, String> {
    let bad = || format!("--{flag} needs {what}, not “{value}”");
    value
        .split(',')
        .map(|p| p.trim().parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(bad))
        .collect()
}

pub fn canonical(name: &str) -> Option<&'static str> {
    let want = name.trim().trim_start_matches("--").to_lowercase().replace('_', "-");
    NAMES.iter().find(|n| **n == want).copied()
}

fn edge_list(e: [bool; 4]) -> String {
    let names = ["top", "bottom", "left", "right"];
    let on: Vec<&str> = names.iter().zip(e).filter(|(_, on)| *on).map(|(n, _)| *n).collect();
    if on.is_empty() { "none".into() } else { on.join(",") }
}

fn hex(c: Rgb) -> String {
    let [r, g, b] = c.to_u8();
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn ink_name(i: Ink) -> String {
    match i {
        Ink::Theme => "theme".into(),
        Ink::Album => "album".into(),
        Ink::Fixed(c) => hex(c),
    }
}

impl Options {
    pub fn part(&self, part: Part) -> Show {
        self.parts[part as usize]
    }

    fn apply_preset(&mut self) {
        let base = if self.full {
            Self {
                layer: Layer::Overlay,
                anchor: Edges { top: true, bottom: true, left: true, right: true },
                margin: [0; 4],
                size: if self.ndi.is_some() { NDI_FULL_SIZE } else { (0, 0) },
                focus: None,
                padding: None,
                background: Fill::Scenery,
                ..Self::default()
            }
        } else {
            Self::default()
        };
        let free = |name: &str| !self.given.contains(name);
        if free("layer") {
            self.layer = base.layer;
        }
        if free("anchor") {
            self.anchor = base.anchor;
        }
        if free("margin") {
            self.margin = base.margin;
        }
        if free("size") {
            self.size = base.size;
        }
        if free("focus") {
            self.focus = base.focus;
        }
        if free("padding") {
            self.padding = base.padding;
        }
        if free("background") {
            self.background = base.background;
        }
        for part in Part::ALL {
            if !self.given.contains(part.name()) {
                self.parts[*part as usize] = part.preset(self.full);
            }
        }
    }

    pub fn placement_error(&self) -> Option<String> {
        if self.ndi.is_some() {
            return (self.size.0 == 0 || self.size.1 == 0).then(|| "NDI streams need a fixed --size; 0 only stretches a layer surface between anchors".into());
        }
        let a = self.anchor;
        if self.size.0 == 0 && !(a.left && a.right) {
            return Some("a width of 0 stretches the widget, so it needs --anchor with both left and right".into());
        }
        if self.size.1 == 0 && !(a.top && a.bottom) {
            return Some("a height of 0 stretches the widget, so it needs --anchor with both top and bottom".into());
        }
        None
    }

    pub fn placement(&self) -> (&Option<String>, Layer, Edges, [i32; 4], (u32, u32)) {
        (&self.output, self.layer, self.anchor, self.margin, self.size)
    }

    pub fn ndi_source(&self) -> Option<String> {
        let name = self.ndi.as_deref()?;
        Some(match (name, self.name.as_str()) {
            ("", "default") => "Rhylo".into(),
            ("", widget) => format!("Rhylo {widget}"),
            (name, _) => name.to_string(),
        })
    }

    pub fn ndi_size(&self) -> (u32, u32) {
        let s = self.ndi_scale as f64;
        ((self.size.0 as f64 * s).round().max(1.0) as u32, (self.size.1 as f64 * s).round().max(1.0) as u32)
    }

    pub fn show(&self, name: &str) -> String {
        let auto = |v: Option<String>| v.unwrap_or_else(|| "auto".into());
        let trim = |v: f32| v.to_string();
        match name {
            "name" => self.name.clone(),
            "output" => self.output.clone().unwrap_or_else(|| "any".into()),
            "layer" => match self.layer {
                Layer::Background => "background",
                Layer::Bottom => "bottom",
                Layer::Top => "top",
                Layer::Overlay => "overlay",
            }
            .into(),
            "anchor" => edge_list([self.anchor.top, self.anchor.bottom, self.anchor.left, self.anchor.right]),
            "margin" => self.margin.map(|m| m.to_string()).join(","),
            "size" => format!("{}x{}", self.size.0, self.size.1),
            "lines" => self.lines.to_string(),
            "focus" => auto(self.focus.map(trim)),
            "align" => match self.align {
                Some(TextAlign::Left) => "left",
                Some(TextAlign::Center) => "center",
                Some(TextAlign::Right) => "right",
                None => "auto",
            }
            .into(),
            "padding" => auto(self.padding.map(trim)),
            "inner-fade" => edge_list([self.inner_fade[0], self.inner_fade[1], false, false]),
            "inner-fade-size" => auto(self.inner_fade_size.map(trim)),
            "font" => auto(self.font.clone()),
            "font-weight" => auto(self.font_weight.map(|w| w.to_string())),
            "font-size" => auto(self.font_size.map(trim)),
            "line-height" => auto(self.line_height.map(trim)),
            "letter-spacing" => trim(self.letter_spacing),
            "italic" => if self.italic { "on" } else { "off" }.into(),
            "color" => ink_name(self.color),
            "highlight-color" => auto(self.highlight.map(ink_name)),
            "inactive-opacity" => trim(self.inactive_opacity),
            "shadow" => trim(self.shadow),
            "outline" => trim(self.outline),
            "background" => match self.background {
                Fill::None => "none",
                Fill::Solid => "solid",
                Fill::Scenery => "scenery",
            }
            .into(),
            "background-color" => {
                let c = self.background_color;
                format!("{}{:02x}", hex(Rgb::new(c[0], c[1], c[2])), (c[3] * 255.0).round() as u8)
            }
            "opacity" => trim(self.opacity),
            "hide-when-idle" => if self.hide_when_idle { "on" } else { "off" }.into(),
            "idle-text" => self.idle_text.clone().unwrap_or_default(),
            "clip" => self.clip.map(|c| c.map(trim).join(",")).unwrap_or_else(|| "none".into()),
            "clip-radius" => trim(self.clip_radius),
            "fade-edges" => edge_list(self.fade_edges),
            "fade-size" => trim(self.fade_size),
            "ndi" => match self.ndi.as_deref() {
                None => "off".into(),
                Some("") => "on".into(),
                Some(n) => n.to_string(),
            },
            "ndi-fps" => trim(self.ndi_fps),
            "ndi-scale" => trim(self.ndi_scale),
            "ndi-overview" => if self.ndi_overview { "on" } else { "off" }.into(),
            "full" => if self.full { "on" } else { "off" }.into(),
            "interactive" => match self.interactive {
                Input::Off => "off",
                Input::Parts => "parts",
                Input::All => "all",
            }
            .into(),
            other => match Part::named(other).map(|p| self.part(p)) {
                Some(Show::Off) => "off",
                Some(Show::On) => "on",
                Some(Show::Auto) => "auto",
                None => "",
            }
            .into(),
        }
    }

    pub fn describe(&self) -> serde_json::Value {
        NAMES.iter().map(|n| (n.to_string(), serde_json::Value::String(self.show(n)))).collect::<serde_json::Map<_, _>>().into()
    }

    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let Some(flag) = canonical(name) else {
            return Err(format!("unknown widget option “{name}”"));
        };
        let v = value.trim();
        match flag {
            "name" => {
                if v.is_empty() || v.len() > 64 || !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) || v.starts_with('.') {
                    return Err(format!("--name needs letters, digits, dots, dashes or underscores (up to 64), not “{value}”"));
                }
                self.name = v.to_string();
            }
            "output" => self.output = (!v.is_empty() && v != "any").then(|| v.to_string()),
            "layer" => {
                self.layer = match one_of(flag, v, &["background", "bottom", "top", "overlay"])? {
                    "background" => Layer::Background,
                    "bottom" => Layer::Bottom,
                    "top" => Layer::Top,
                    _ => Layer::Overlay,
                }
            }
            "anchor" => self.anchor = edges(flag, v)?,
            "margin" => {
                let n = numbers(flag, v, "1, 2 or 4 whole numbers of pixels: ALL, VERTICAL,HORIZONTAL or TOP,RIGHT,BOTTOM,LEFT")?;
                let m: Vec<i32> = n.iter().map(|x| x.round().clamp(-10000.0, 10000.0) as i32).collect();
                self.margin = match m.as_slice() {
                    [a] => [*a; 4],
                    [v, h] => [*v, *h, *v, *h],
                    [t, r, b, l] => [*t, *r, *b, *l],
                    _ => return Err(format!("--margin needs 1, 2 or 4 numbers of pixels: ALL, VERTICAL,HORIZONTAL or TOP,RIGHT,BOTTOM,LEFT, not “{value}”")),
                };
            }
            "size" => {
                let bad = || format!("--size needs WIDTHxHEIGHT in pixels from 0 to 16384, e.g. 900x200 (0 stretches between opposite anchors), not “{value}”");
                let (w, h) = v.to_lowercase().split_once('x').map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).ok_or_else(bad)?;
                let (w, h) = (w.parse::<u32>().map_err(|_| bad())?, h.parse::<u32>().map_err(|_| bad())?);
                if w > 16384 || h > 16384 {
                    return Err(bad());
                }
                self.size = (w, h);
            }
            "lines" => self.lines = number(flag, v, 0.0, 50.0, "a whole number of lines")?.round() as u16,
            "focus" => self.focus = if v == "auto" { None } else { Some(number(flag, v, 0.0, 1.0, "a position (or auto)")?) },
            "align" => {
                self.align = match one_of(flag, v, &["left", "center", "right", "auto"])? {
                    "left" => Some(TextAlign::Left),
                    "center" => Some(TextAlign::Center),
                    "right" => Some(TextAlign::Right),
                    _ => None,
                }
            }
            "padding" => self.padding = if v == "auto" { None } else { Some(number(flag, v, 0.0, 2000.0, "a number of pixels (or auto)")?) },
            "inner-fade" => {
                let bad = || format!("--inner-fade needs top, bottom, top,bottom, all or none, not “{value}”");
                let e = edges(flag, v).map_err(|_| bad())?;
                if (e.left || e.right) && !(e.left && e.right && e.top && e.bottom) {
                    return Err(bad());
                }
                self.inner_fade = [e.top, e.bottom];
            }
            "inner-fade-size" => self.inner_fade_size = if v == "auto" { None } else { Some(number(flag, v, 0.0, 2000.0, "a number of pixels (or auto)")?) },
            "font" => self.font = (!v.is_empty() && v != "auto").then(|| v.to_string()),
            "font-weight" => {
                self.font_weight = match v.to_lowercase().as_str() {
                    "auto" => None,
                    "thin" => Some(100),
                    "light" => Some(300),
                    "regular" | "normal" => Some(400),
                    "medium" => Some(500),
                    "semibold" => Some(600),
                    "bold" => Some(700),
                    "extrabold" => Some(800),
                    "black" => Some(900),
                    _ => Some(number(flag, v, 100.0, 900.0, "a weight (or thin, light, regular, medium, semibold, bold, extrabold, black)")?.round() as u16),
                }
            }
            "font-size" => self.font_size = if v == "auto" { None } else { Some(number(flag, v, 6.0, 400.0, "a size in pixels")?) },
            "line-height" => self.line_height = if v == "auto" { None } else { Some(number(flag, v, 0.6, 4.0, "a multiple of the font size")?) },
            "letter-spacing" => self.letter_spacing = number(flag, v, -0.2, 1.0, "a spacing in em")?,
            "italic" => self.italic = switch(flag, v)?,
            "color" => self.color = ink(flag, v)?,
            "highlight-color" => self.highlight = if v == "auto" { None } else { Some(ink(flag, v)?) },
            "inactive-opacity" => self.inactive_opacity = number(flag, v, 0.0, 1.0, "an opacity")?,
            "shadow" => self.shadow = number(flag, v, 0.0, 1.0, "a strength")?,
            "outline" => self.outline = number(flag, v, 0.0, 6.0, "a width in pixels")?,
            "background" => {
                self.background = match one_of(flag, v, &["none", "solid", "scenery"])? {
                    "none" => Fill::None,
                    "solid" => Fill::Solid,
                    _ => Fill::Scenery,
                }
            }
            "background-color" => self.background_color = color(flag, v)?,
            "opacity" => self.opacity = number(flag, v, 0.0, 1.0, "an opacity")?,
            "hide-when-idle" => self.hide_when_idle = switch(flag, v)?,
            "idle-text" => self.idle_text = (!v.is_empty()).then(|| value.to_string()),
            "clip" if v == "none" => self.clip = None,
            "clip" => {
                let n = numbers(flag, v, "X,Y,WIDTH,HEIGHT in pixels, or none")?;
                match n.as_slice() {
                    [x, y, w, h] if *w >= 0.0 && *h >= 0.0 => self.clip = Some([*x, *y, *w, *h]),
                    _ => return Err(format!("--clip needs X,Y,WIDTH,HEIGHT in pixels (width and height not negative), or none, not “{value}”")),
                }
            }
            "clip-radius" => self.clip_radius = number(flag, v, 0.0, 4096.0, "a radius in pixels")?,
            "fade-edges" => {
                let e = edges(flag, v)?;
                self.fade_edges = [e.top, e.bottom, e.left, e.right];
            }
            "fade-size" => self.fade_size = number(flag, v, 0.0, 2000.0, "a number of pixels")?,
            "ndi" => {
                self.ndi = match parse_bool(v) {
                    Some(true) => Some(String::new()),
                    Some(false) => None,
                    None if v.is_empty() => None,
                    None if v.chars().count() > 200 || v.chars().any(char::is_control) => {
                        return Err(format!("--ndi needs on, off or a source name of up to 200 characters, not “{value}”"));
                    }
                    None => Some(v.to_string()),
                }
            }
            "ndi-fps" => self.ndi_fps = number(flag, v, 1.0, 240.0, "frames per second")?,
            "ndi-scale" => self.ndi_scale = number(flag, v, 0.25, 4.0, "a multiple of the size")?,
            "ndi-overview" => self.ndi_overview = switch(flag, v)?,
            "full" => self.full = switch(flag, v)?,
            "interactive" => {
                self.interactive = match parse_bool(v) {
                    Some(true) => Input::All,
                    Some(false) => Input::Off,
                    None => match one_of(flag, v, &["all", "parts", "off"])? {
                        "all" => Input::All,
                        "parts" => Input::Parts,
                        _ => Input::Off,
                    },
                }
            }
            other => {
                let Some(part) = Part::named(other) else {
                    return Err(format!("unknown widget option “{name}”"));
                };
                self.parts[part as usize] = match parse_bool(v) {
                    Some(true) => Show::On,
                    Some(false) => Show::Off,
                    None if v.eq_ignore_ascii_case("auto") => Show::Auto,
                    None => return Err(format!("--{flag} needs on, off or auto, not “{value}”")),
                };
            }
        }
        self.given.insert(flag);
        if matches!(flag, "full" | "ndi") {
            self.apply_preset();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_parse_and_reject_like_the_flags() {
        let mut o = Options::default();
        o.set("--font-size", "28").unwrap();
        o.set("margin", "4,8").unwrap();
        o.set("anchor", "top,left,right").unwrap();
        o.set("color", "#fa0").unwrap();
        o.set("fade-edges", "top,bottom").unwrap();
        o.set("size", "0x120").unwrap();
        assert_eq!(o.font_size, Some(28.0));
        assert_eq!(o.margin, [4, 8, 4, 8]);
        assert!(o.anchor.top && o.anchor.left && o.anchor.right && !o.anchor.bottom);
        assert_eq!(o.color, Ink::Fixed(Rgb::new(1.0, 2.0 / 3.0, 0.0)));
        assert_eq!(o.fade_edges, [true, true, false, false]);
        assert_eq!(o.size, (0, 120));
        assert!(o.set("font-size", "2").unwrap_err().contains("from 6 to 400"));
        assert!(o.set("layer", "middle").is_err());
        assert!(o.set("name", "../x").is_err());
        assert!(o.set("clip", "1,2,3").is_err());
        assert!(o.set("nope", "1").is_err());
        assert_eq!(o.inner_fade, [true, true]);
        o.set("inner-fade", "bottom").unwrap();
        assert_eq!(o.inner_fade, [false, true]);
        o.set("inner-fade", "none").unwrap();
        assert_eq!(o.inner_fade, [false, false]);
        o.set("inner-fade", "all").unwrap();
        assert_eq!(o.inner_fade, [true, true]);
        assert!(o.set("inner-fade", "left").unwrap_err().contains("top, bottom"));
        o.set("inner-fade-size", "60").unwrap();
        assert_eq!(o.inner_fade_size, Some(60.0));
        o.set("inner-fade-size", "auto").unwrap();
        assert_eq!(o.inner_fade_size, None);
        assert!(o.set("inner-fade-size", "-3").is_err());
        assert_eq!(color("c", "#00000080").unwrap()[3], 128.0 / 255.0);
        assert!(o.placement_error().is_none());
        o.set("anchor", "top").unwrap();
        assert!(o.placement_error().is_some());
        o.set("ndi", "on").unwrap();
        assert!(o.placement_error().unwrap().contains("NDI"));
        o.set("size", "640x120").unwrap();
        assert!(o.placement_error().is_none());
        assert_eq!(o.ndi_source().as_deref(), Some("Rhylo"));
        o.set("name", "stage").unwrap();
        assert_eq!(o.ndi_source().as_deref(), Some("Rhylo stage"));
        o.set("ndi", "Stream Lyrics").unwrap();
        assert_eq!(o.ndi_source().as_deref(), Some("Stream Lyrics"));
        o.set("ndi-scale", "2").unwrap();
        assert_eq!(o.ndi_size(), (1280, 240));
        assert!(o.set("ndi-fps", "0").is_err());
        assert!(o.ndi_overview);
        o.set("ndi-overview", "off").unwrap();
        assert_eq!((o.ndi_overview, o.show("ndi-overview").as_str()), (false, "off"));
        assert!(o.set("ndi-overview", "maybe").is_err());
        o.set("ndi", "off").unwrap();
        assert_eq!(o.ndi_source(), None);
    }

    #[test]
    fn shown_values_read_back_the_same() {
        let mut o = Options::default();
        for (k, v) in [("color", "#ffd479"), ("highlight-color", "album"), ("clip", "10,20,300,40.5"), ("fade-edges", "top,bottom"), ("inner-fade", "top"), ("inner-fade-size", "42.5"), ("font-weight", "bold"), ("idle-text", "♪"), ("italic", "on"), ("ndi", "Stage"), ("ndi-fps", "30"), ("ndi-scale", "1.5"), ("focus", "auto"), ("cover", "on"), ("lyrics", "off"), ("interactive", "parts")] {
            o.set(k, v).unwrap();
        }
        let mut again = Options::default();
        for n in NAMES {
            again.set(n, &o.show(n)).unwrap();
        }
        assert_eq!(again.describe(), o.describe());
    }

    #[test]
    fn a_plain_widget_shows_only_lyrics() {
        let o = Options::default();
        for part in [Part::Cover, Part::Title, Part::Progress, Part::Buttons, Part::Volume, Part::Messages] {
            assert_eq!(o.part(part), Show::Off, "{}", part.name());
        }
        assert_eq!(o.part(Part::Lyrics), Show::On);
        assert_eq!(o.interactive, Input::Off);
        assert!(!o.full);
    }

    #[test]
    fn full_covers_the_screen_and_keeps_what_was_asked_for() {
        let mut o = Options::default();
        o.set("volume", "off").unwrap();
        o.set("layer", "background").unwrap();
        o.set("full", "on").unwrap();
        assert_eq!((o.size, o.margin, o.background), ((0, 0), [0; 4], Fill::Scenery));
        assert_eq!(o.layer, Layer::Background);
        assert_eq!(o.part(Part::Volume), Show::Off);
        assert_eq!(o.part(Part::Cover), Show::Auto);
        assert!(o.placement_error().is_none());
        o.set("ndi", "on").unwrap();
        assert_eq!(o.size, (1920, 1080));
        o.set("ndi", "off").unwrap();
        o.set("cover", "on").unwrap();
        o.set("full", "off").unwrap();
        assert_eq!(o.size, (900, 200));
        assert_eq!((o.part(Part::Cover), o.part(Part::Title)), (Show::On, Show::Off));
        assert_eq!(o.layer, Layer::Background);
        assert!(o.set("cover", "maybe").unwrap_err().contains("on, off or auto"));
        o.set("interactive", "on").unwrap();
        assert_eq!(o.interactive, Input::All);
    }
}
