use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const SPICY_KEY_ENV: &str = "SPICY_LYRICS_SECRET_KEY";
pub const SPICY_PUBLIC_KEY: &str = "sl_pk_4O-kSt6IdtyWAAmTxk1cg1kC0xYj2JPWqZNsmNrhUxA";
pub const SPICY_CHECKED_RESULTS: std::ops::RangeInclusive<u32> = 1..=20;
pub const SPICY_KEEP_CHECK_HOURS: std::ops::RangeInclusive<f64> = 0.25..=6.0;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub player: PlayerConfig,
    pub providers: ProvidersConfig,
    pub appearance: AppearanceConfig,
    pub lyrics: LyricsConfig,
    pub scroll: ScrollConfig,
    pub sync: SyncConfig,
    pub controls: ControlsConfig,
    pub cache: CacheConfig,
    pub updates: UpdatesConfig,
    pub general: GeneralConfig,
    pub logs: LogsConfig,
    pub desktop: DesktopConfig,
    pub ndi: NdiConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NdiResolution {
    Hd,
    FullHd,
    Qhd,
    Uhd,
    Vertical,
    Custom,
}

impl NdiResolution {
    pub const ALL: [NdiResolution; 6] = [Self::Hd, Self::FullHd, Self::Qhd, Self::Uhd, Self::Vertical, Self::Custom];

    fn size(self) -> Option<(u32, u32)> {
        match self {
            Self::Hd => Some((1280, 720)),
            Self::FullHd => Some((1920, 1080)),
            Self::Qhd => Some((2560, 1440)),
            Self::Uhd => Some((3840, 2160)),
            Self::Vertical => Some((1080, 1920)),
            Self::Custom => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NdiBackground {
    App,
    Transparent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NdiPart {
    App,
    On,
    Off,
}

impl NdiPart {
    pub const ALL: [NdiPart; 3] = [Self::App, Self::On, Self::Off];
}

pub const NDI_RATES: [u32; 6] = [24, 25, 30, 50, 60, 120];
pub const NDI_SIDE: std::ops::RangeInclusive<u32> = 64..=4096;
pub const NDI_SCALE: std::ops::RangeInclusive<f32> = 0.25..=4.0;
pub const NDI_SOURCE: &str = "Rhylo";
const NDI_SOURCE_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NdiConfig {
    pub enabled: bool,
    pub source: String,
    pub resolution: NdiResolution,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub scale: f32,
    pub background: NdiBackground,
    pub hide_when_idle: bool,
    pub cover: NdiPart,
    pub title: NdiPart,
    pub progress: NdiPart,
    pub buttons: NdiPart,
    pub volume: NdiPart,
    pub lyrics: NdiPart,
}

impl Default for NdiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            source: String::new(),
            resolution: NdiResolution::FullHd,
            width: 1920,
            height: 1080,
            fps: 60,
            scale: 1.0,
            background: NdiBackground::App,
            hide_when_idle: false,
            cover: NdiPart::App,
            title: NdiPart::App,
            progress: NdiPart::App,
            buttons: NdiPart::App,
            volume: NdiPart::App,
            lyrics: NdiPart::App,
        }
    }
}

impl NdiConfig {
    pub fn clean_source(name: &str) -> String {
        let name: String = name.chars().filter(|c| !c.is_control()).take(NDI_SOURCE_CHARS).collect();
        name.trim().to_string()
    }

    pub fn source_name(&self) -> String {
        let name = Self::clean_source(&self.source);
        if name.is_empty() { NDI_SOURCE.to_string() } else { name }
    }

    pub fn size(&self) -> (u32, u32) {
        let side = |v: u32| v.clamp(*NDI_SIDE.start(), *NDI_SIDE.end());
        self.resolution.size().unwrap_or((side(self.width), side(self.height)))
    }

    pub fn rate(&self) -> f32 {
        self.fps.clamp(1, 240) as f32
    }

    pub fn zoom(&self) -> f32 {
        if self.scale.is_finite() { self.scale.clamp(*NDI_SCALE.start(), *NDI_SCALE.end()) } else { 1.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scenery {
    #[serde(alias = "flow")]
    Drift,
    Still,
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowLayout {
    Auto,
    Side,
    Stacked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SongSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToastPosition {
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl ToastPosition {
    pub const ALL: [ToastPosition; 6] = [Self::Top, Self::Bottom, Self::TopLeft, Self::TopRight, Self::BottomLeft, Self::BottomRight];

    pub fn top(self) -> bool {
        matches!(self, Self::Top | Self::TopLeft | Self::TopRight)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HoverHighlight {
    Colored,
    Box,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Processor {
    Gpu,
    Cpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphicsCard {
    Automatic,
    Integrated,
    Dedicated,
}

impl GraphicsCard {
    pub const ALL: [GraphicsCard; 3] = [Self::Automatic, Self::Integrated, Self::Dedicated];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SceneryQuality {
    Low,
    Balanced,
    Full,
}

impl SceneryQuality {
    pub const ALL: [SceneryQuality; 3] = [Self::Low, Self::Balanced, Self::Full];

    pub fn step(self) -> u32 {
        match self {
            Self::Low => 16,
            Self::Balanced => 8,
            Self::Full => 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DesktopConfig {
    pub scenery: Scenery,
    pub scenery_motion: f32,
    pub scenery_vibrance: f32,
    pub scenery_dim: f32,
    pub glass_blur: f32,
    pub window_opacity: f32,
    pub animation_speed: f32,
    pub text_size: f32,
    pub font_family: String,
    pub ui_font_family: String,
    pub font_weight: u16,
    pub depth_blur: bool,
    pub layout: WindowLayout,
    pub song_side: SongSide,
    pub immersive_cover: ImmersiveCover,
    pub expand_immersive_cover: ImmersiveCover,
    pub immersive_vignette: bool,
    pub toast_position: ToastPosition,
    pub start_fullscreen: bool,
    pub hide_cursor: bool,
    pub max_fps: u32,
    pub unfocused_fps: u32,
    pub allow_tearing: bool,
    pub lyrics_renderer: Processor,
    pub graphics_card: GraphicsCard,
    pub scenery_quality: SceneryQuality,
    pub scenery_fps: u32,
    pub pause_hidden: bool,
    pub status_style: bool,
    pub status_vocals: bool,
    pub show_volume: bool,
    pub show_performance: bool,
    pub hover_highlight: HoverHighlight,
    pub animated_covers: AnimatedCoversConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ImmersiveCover {
    Off,
    Animated,
    On,
}

impl ImmersiveCover {
    pub const ALL: [ImmersiveCover; 3] = [Self::Off, Self::Animated, Self::On];
}

impl<'de> Deserialize<'de> for ImmersiveCover {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Flag(bool),
            Name(String),
        }
        match Raw::deserialize(d)? {
            Raw::Flag(on) => Ok(if on { Self::On } else { Self::Off }),
            Raw::Name(name) => match name.as_str() {
                "off" => Ok(Self::Off),
                "animated" => Ok(Self::Animated),
                "on" => Ok(Self::On),
                other => Err(serde::de::Error::unknown_variant(other, &["off", "animated", "on"])),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CoverCache {
    Disk,
    Stream,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CoverShape {
    Square,
    Tall,
}

pub const FPS_LIMITS: [u32; 11] = [0, 30, 60, 75, 90, 120, 144, 165, 240, 300, 360];
pub const UNFOCUSED_LIMITS: [u32; 6] = [0, 5, 15, 30, 60, 120];
pub const SCENERY_LIMITS: [u32; 4] = [0, 15, 30, 60];
pub const SQUARE_QUALITIES: [u32; 6] = [486, 768, 960, 1080, 1920, 2160];
pub const TALL_QUALITIES: [(u32, u32); 6] = [(486, 648), (664, 886), (830, 1108), (1080, 1440), (1662, 2216), (2048, 2732)];
pub const COVER_CACHE_LIMITS_MB: [u32; 6] = [256, 512, 1024, 2048, 5120, 0];
pub const COVER_LOOKUP_DAYS: [u32; 4] = [1, 7, 30, 0];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AnimatedCoversConfig {
    pub enabled: bool,
    pub immersive_only: bool,
    pub play_when_paused: bool,
    pub square_quality: u32,
    pub tall_quality: u32,
    pub expanded_shape: CoverShape,
    pub cache: CoverCache,
    pub cache_limit_mb: u32,
    pub lookup_days: u32,
}

impl Default for AnimatedCoversConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            immersive_only: false,
            play_when_paused: false,
            square_quality: 1080,
            tall_quality: 1440,
            expanded_shape: CoverShape::Square,
            cache: CoverCache::Disk,
            cache_limit_mb: 1024,
            lookup_days: 30,
        }
    }
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            scenery: Scenery::Drift,
            scenery_motion: 1.0,
            scenery_vibrance: 0.7,
            scenery_dim: 0.42,
            glass_blur: 0.6,
            window_opacity: 1.0,
            animation_speed: 1.0,
            text_size: 40.0,
            font_family: String::new(),
            ui_font_family: String::new(),
            font_weight: 700,
            depth_blur: true,
            layout: WindowLayout::Auto,
            song_side: SongSide::Left,
            immersive_cover: ImmersiveCover::Animated,
            expand_immersive_cover: ImmersiveCover::Off,
            immersive_vignette: true,
            toast_position: ToastPosition::Bottom,
            start_fullscreen: false,
            hide_cursor: true,
            max_fps: 0,
            unfocused_fps: 0,
            allow_tearing: false,
            lyrics_renderer: Processor::Gpu,
            graphics_card: GraphicsCard::Automatic,
            scenery_quality: SceneryQuality::Balanced,
            scenery_fps: 0,
            pause_hidden: true,
            status_style: false,
            status_vocals: false,
            show_volume: true,
            show_performance: false,
            hover_highlight: HoverHighlight::Colored,
            animated_covers: AnimatedCoversConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GeneralConfig {
    pub live_reload: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self { live_reload: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Off,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    pub const ALL: [LogLevel; 6] = [Self::Off, Self::Error, Self::Warn, Self::Info, Self::Debug, Self::Trace];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    pub fn filter(self) -> crate::logs::Filter {
        use crate::logs::Filter;
        match self {
            Self::Off => Filter::Off,
            Self::Error => Filter::Error,
            Self::Warn => Filter::Warn,
            Self::Info => Filter::Info,
            Self::Debug => Filter::Debug,
            Self::Trace => Filter::Trace,
        }
    }
}

pub const KEEP_LOG_DAYS: [u32; 7] = [1, 3, 7, 14, 30, 90, 0];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LogsConfig {
    pub level: LogLevel,
    pub keep_days: u32,
}

impl Default for LogsConfig {
    fn default() -> Self {
        Self {
            level: LogLevel::Info,
            keep_days: 7,
        }
    }
}

impl LogsConfig {
    pub fn keep(&self) -> Option<std::time::Duration> {
        (self.keep_days > 0).then(|| std::time::Duration::from_secs(u64::from(self.keep_days) * 86_400))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdatesConfig {
    pub check: bool,
    pub auto_install: bool,
}

impl Default for UpdatesConfig {
    fn default() -> Self {
        Self {
            check: true,
            auto_install: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClickSeek {
    Off,
    Lines,
    Words,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScrollConfig {
    pub staggered: bool,
    pub smooth: bool,
    pub speed: f64,
    pub lead_ms: u32,
    pub hold_background: bool,
    pub click_seek: ClickSeek,
}

impl Default for ScrollConfig {
    fn default() -> Self {
        Self {
            staggered: false,
            smooth: false,
            speed: 1.0,
            lead_ms: 250,
            hold_background: false,
            click_seek: ClickSeek::Lines,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlayerMode {
    Auto,
    Fixed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlayerConfig {
    pub mode: PlayerMode,
    pub target: String,
    pub preferred: Vec<String>,
    pub poll_interval_ms: u64,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self {
            mode: PlayerMode::Auto,
            target: String::new(),
            preferred: vec!["spotifast".into(), "spotify".into()],
            poll_interval_ms: 1000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchTier {
    Exact,
    Likely,
    Version,
    OtherArtist,
    Related,
}

impl MatchTier {
    pub const ALL: [MatchTier; 5] = [
        MatchTier::Exact,
        MatchTier::Likely,
        MatchTier::Version,
        MatchTier::OtherArtist,
        MatchTier::Related,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MatchTier::Exact => "exact",
            MatchTier::Likely => "likely",
            MatchTier::Version => "version",
            MatchTier::OtherArtist => "other artist",
            MatchTier::Related => "related",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProvidersConfig {
    pub order: Vec<String>,
    pub disabled: Vec<String>,
    pub local_library: LocalLibraryConfig,
    pub spicy_lyrics: SpicyConfig,
    pub lrc_red: SearchProviderConfig,
    pub unison: SearchProviderConfig,
    pub lrcmux: SearchProviderConfig,
    pub lrclib: SearchProviderConfig,
    pub prefer_synced: bool,
}

impl Default for ProvidersConfig {
    fn default() -> Self {
        Self {
            order: vec![
                "local-library".into(),
                "spicy-lyrics".into(),
                "lrc-red".into(),
                "unison".into(),
                "lrcmux".into(),
                "lrclib".into(),
            ],
            disabled: Vec::new(),
            local_library: LocalLibraryConfig::default(),
            spicy_lyrics: SpicyConfig::default(),
            lrc_red: SearchProviderConfig::default(),
            unison: SearchProviderConfig::default(),
            lrcmux: SearchProviderConfig::default(),
            lrclib: SearchProviderConfig::default(),
            prefer_synced: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SearchProviderConfig {
    pub duration_tolerance_secs: f64,
}

impl Default for SearchProviderConfig {
    fn default() -> Self {
        Self {
            duration_tolerance_secs: 2.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LocalLibraryConfig {
    pub duration_tolerance_secs: f64,
    pub default_dir: String,
    pub prioritize: bool,
}

impl Default for LocalLibraryConfig {
    fn default() -> Self {
        Self {
            duration_tolerance_secs: 2.0,
            default_dir: String::new(),
            prioritize: true,
        }
    }
}

impl LocalLibraryConfig {
    pub fn import_start(&self) -> Option<String> {
        let dir = self.default_dir.trim();
        if dir.is_empty() || !crate::library::expand_path(dir).is_dir() {
            return None;
        }
        Some(format!("{}/", dir.trim_end_matches('/')))
    }
}

impl ProvidersConfig {
    pub fn is_enabled(&self, id: &str) -> bool {
        !self.disabled.iter().any(|d| d == id)
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) {
        self.disabled.retain(|d| d != id);
        if !enabled {
            self.disabled.push(id.to_string());
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SpicyConfig {
    pub use_own_key: bool,
    pub api_key: String,
    pub min_tier: MatchTier,
    pub check_results: bool,
    pub checked_results: u32,
    pub keep_check_hours: f64,
}

impl Default for SpicyConfig {
    fn default() -> Self {
        Self {
            use_own_key: false,
            api_key: String::new(),
            min_tier: MatchTier::Exact,
            check_results: true,
            checked_results: 5,
            keep_check_hours: 6.0,
        }
    }
}

impl SpicyConfig {
    pub fn effective_key(&self) -> String {
        self.own_key().unwrap_or_else(|| SPICY_PUBLIC_KEY.to_string())
    }

    pub fn own_key(&self) -> Option<String> {
        if let Ok(k) = std::env::var(SPICY_KEY_ENV) {
            let k = k.trim().to_string();
            if !k.is_empty() {
                return Some(k);
            }
        }
        let k = self.api_key.trim();
        (self.use_own_key && !k.is_empty()).then(|| k.to_string())
    }

    pub fn key_from_env(&self) -> bool {
        std::env::var(SPICY_KEY_ENV)
            .map(|k| !k.trim().is_empty())
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Renderer {
    Cell,
    Pixel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VisualStyle {
    #[serde(alias = "spring")]
    Rise,
    #[serde(alias = "bloom")]
    Flow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Background {
    None,
    Solid,
    Gradient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Alignment {
    Left,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyllableSpacing {
    #[default]
    Joined,
    Separate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppearanceConfig {
    pub renderer: Renderer,
    pub style: VisualStyle,
    pub album_theming: bool,
    pub background: Background,
    pub album_art: bool,
    pub show_header: bool,
    pub source_in_header: bool,
    pub clean_titles: bool,
    pub show_progress: bool,
    pub show_status: bool,
    pub alignment: Alignment,
    pub line_gap: u16,
    pub depth_dimming: bool,
    pub fade_previous: bool,
    pub contrast: f32,
    pub fps: u32,
    pub pixel_fps: u32,
    pub font_family: String,
    pub font_weight: u16,
    pub font_scale: f32,
    pub glow: bool,
    pub emphasis: bool,
    pub syllable_spacing: SyllableSpacing,
    pub flow_merge_words: bool,
    pub mouse: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            renderer: Renderer::Pixel,
            style: VisualStyle::Rise,
            album_theming: true,
            background: Background::Gradient,
            album_art: true,
            show_header: true,
            source_in_header: true,
            clean_titles: true,
            show_progress: true,
            show_status: true,
            alignment: Alignment::Left,
            line_gap: 1,
            depth_dimming: true,
            fade_previous: false,
            contrast: 1.0,
            fps: 60,
            pixel_fps: 30,
            font_family: String::new(),
            font_weight: 700,
            font_scale: 2.0,
            glow: false,
            emphasis: true,
            syllable_spacing: SyllableSpacing::Joined,
            flow_merge_words: false,
            mouse: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LyricsConfig {
    pub romanization: bool,
    pub translation: bool,
    pub background_vocals: bool,
    pub fix_background_lines: bool,
    pub interludes: bool,
    pub interlude_threshold_secs: f64,
    pub reserve_interlude_space: bool,
    pub interludes_over_background: bool,
    pub join_split_words: bool,
    pub resume_follow_secs: f64,
}

impl Default for LyricsConfig {
    fn default() -> Self {
        Self {
            romanization: false,
            translation: false,
            background_vocals: true,
            fix_background_lines: false,
            interludes: true,
            interlude_threshold_secs: 3.0,
            reserve_interlude_space: false,
            interludes_over_background: false,
            join_split_words: false,
            resume_follow_secs: 5.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncConfig {
    pub offset_ms: i64,
    pub smoothing: bool,
    pub snap_threshold_ms: u64,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            offset_ms: 0,
            smoothing: true,
            snap_threshold_ms: 500,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ControlsConfig {
    pub enabled: bool,
    pub seek_step_secs: u32,
    pub remember_settings: bool,
    pub remember_settings_secs: u32,
}

impl Default for ControlsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            seek_step_secs: 5,
            remember_settings: true,
            remember_settings_secs: 30,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CacheConfig {
    pub enabled: bool,
    pub ttl_days: u32,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            ttl_days: 7,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    SpicyLyrics,
    Rhylo,
}

impl Preset {
    pub const ALL: [Preset; 2] = [Preset::SpicyLyrics, Preset::Rhylo];

    pub fn label(self) -> &'static str {
        match self {
            Preset::SpicyLyrics => "Spicy Lyrics",
            Preset::Rhylo => "Rhylo",
        }
    }

    pub fn apply(self, cfg: &mut Config) {
        let mut d = Config::default();
        if self == Preset::SpicyLyrics {
            d.appearance.font_scale = 2.2;
            d.appearance.glow = true;
            d.appearance.syllable_spacing = SyllableSpacing::Separate;
            d.scroll.lead_ms = 0;
        }
        let a = &mut cfg.appearance;
        let da = d.appearance;
        a.renderer = da.renderer;
        a.style = da.style;
        a.album_theming = da.album_theming;
        a.background = da.background;
        a.album_art = da.album_art;
        a.show_header = da.show_header;
        a.alignment = da.alignment;
        a.line_gap = da.line_gap;
        a.depth_dimming = da.depth_dimming;
        a.fade_previous = da.fade_previous;
        a.contrast = da.contrast;
        a.font_weight = da.font_weight;
        a.font_scale = da.font_scale;
        a.glow = da.glow;
        a.emphasis = da.emphasis;
        a.syllable_spacing = da.syllable_spacing;
        cfg.scroll.staggered = d.scroll.staggered;
        cfg.scroll.smooth = d.scroll.smooth;
        cfg.scroll.speed = d.scroll.speed;
        cfg.scroll.lead_ms = d.scroll.lead_ms;
        cfg.lyrics.background_vocals = d.lyrics.background_vocals;
        cfg.lyrics.interludes = d.lyrics.interludes;
        cfg.lyrics.interlude_threshold_secs = d.lyrics.interlude_threshold_secs;
        cfg.lyrics.reserve_interlude_space = d.lyrics.reserve_interlude_space;
        cfg.lyrics.join_split_words = d.lyrics.join_split_words;
    }

    pub fn detect(cfg: &Config, pixel: bool) -> Option<Preset> {
        let mut cfg = cfg.clone();
        if !pixel {
            cfg.appearance.renderer = Config::default().appearance.renderer;
        }
        let current = serde_json::to_value(&cfg).ok()?;
        Preset::ALL.into_iter().find(|p| {
            let mut c = cfg.clone();
            p.apply(&mut c);
            serde_json::to_value(&c).ok().as_ref() == Some(&current)
        })
    }
}

static BASE_DIR: OnceLock<PathBuf> = OnceLock::new();
static CONFIG_FILE: OnceLock<PathBuf> = OnceLock::new();
static STATE_FILE: OnceLock<PathBuf> = OnceLock::new();
static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();
static LIBRARY_DIR: OnceLock<PathBuf> = OnceLock::new();
static SOCKET: OnceLock<PathBuf> = OnceLock::new();
static LOG_FILE: OnceLock<PathBuf> = OnceLock::new();
static LOG_STDOUT: OnceLock<bool> = OnceLock::new();

pub fn set_base_dir(dir: PathBuf) {
    let _ = BASE_DIR.set(dir);
}

pub fn base_dir() -> Option<&'static Path> {
    BASE_DIR.get().map(PathBuf::as_path)
}

pub fn set_config_file(path: PathBuf) {
    let _ = CONFIG_FILE.set(path);
}

pub fn set_state_file(path: PathBuf) {
    let _ = STATE_FILE.set(path);
}

pub fn state_file() -> PathBuf {
    STATE_FILE.get().cloned().unwrap_or_else(|| state_dir().join("state.json"))
}

pub fn set_cache_dir(dir: PathBuf) {
    let _ = CACHE_DIR.set(dir);
}

pub fn set_library_dir(dir: PathBuf) {
    let _ = LIBRARY_DIR.set(dir);
}

pub fn library_dir() -> PathBuf {
    LIBRARY_DIR.get().cloned().unwrap_or_else(|| data_dir().join("library"))
}

pub fn set_socket(path: PathBuf) {
    let _ = SOCKET.set(path);
}

pub fn set_log_file(path: PathBuf) {
    let _ = LOG_FILE.set(path);
}

pub fn log_file() -> Option<PathBuf> {
    LOG_FILE.get().cloned()
}

pub fn set_log_stdout(on: bool) {
    let _ = LOG_STDOUT.set(on);
}

pub fn log_stdout() -> Option<bool> {
    LOG_STDOUT.get().copied()
}

pub fn logs_dir() -> PathBuf {
    state_dir().join("logs")
}

#[cfg(windows)]
pub fn socket_path() -> PathBuf {
    let path = SOCKET.get().cloned().unwrap_or_else(|| state_dir().join("rhylo.sock"));
    crate::ipc::link::name(&path)
}

#[cfg(not(windows))]
pub fn socket_path() -> PathBuf {
    if let Some(path) = SOCKET.get() {
        return path.clone();
    }
    match (base_dir(), dirs::runtime_dir()) {
        (None, Some(run)) => run.join("rhylo.sock"),
        _ => state_dir().join("rhylo.sock"),
    }
}

pub fn relaunch_args() -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    let mut add = |flag: &str, value: Option<&PathBuf>| {
        if let Some(v) = value {
            args.push(flag.into());
            args.push(v.into());
        }
    };
    add("--base-directory", BASE_DIR.get());
    add("--config", CONFIG_FILE.get());
    add("--state-file", STATE_FILE.get());
    add("--cache-dir", CACHE_DIR.get());
    add("--library-dir", LIBRARY_DIR.get());
    add("--socket", SOCKET.get());
    add("--log-file", LOG_FILE.get());
    if let Some(on) = log_stdout() {
        args.extend(["--log-stdout".into(), if on { "on" } else { "off" }.into()]);
    }
    args
}

fn user_dir(base_rel: &str, system: Option<PathBuf>) -> PathBuf {
    match base_dir().map(Path::to_path_buf).or_else(test_base_dir) {
        Some(base) => base.join(base_rel),
        None => system.unwrap_or_else(|| PathBuf::from(".")),
    }
    .join("rhylo")
}

#[cfg(test)]
fn test_base_dir() -> Option<PathBuf> {
    Some(std::env::temp_dir().join(format!("rhylo-tests-{}", std::process::id())))
}

#[cfg(not(test))]
fn test_base_dir() -> Option<PathBuf> {
    None
}

pub fn uses_default_paths() -> bool {
    test_base_dir().is_none()
        && BASE_DIR.get().is_none()
        && CONFIG_FILE.get().is_none()
        && STATE_FILE.get().is_none()
        && LIBRARY_DIR.get().is_none()
}

pub fn config_dir() -> PathBuf {
    user_dir(".config", dirs::config_dir())
}

pub fn cache_dir() -> PathBuf {
    if let Some(dir) = CACHE_DIR.get() {
        return dir.clone();
    }
    let dir = user_dir(".cache", dirs::cache_dir().or_else(|| Some(std::env::temp_dir())));
    if cfg!(windows) { dir.join("cache") } else { dir }
}

pub fn data_dir() -> PathBuf {
    user_dir(".local/share", dirs::data_dir())
}

pub fn state_dir() -> PathBuf {
    user_dir(".local/state", dirs::state_dir().or_else(dirs::data_local_dir))
}

pub fn prepare_base_dir(dir: &Path) -> Result<PathBuf> {
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let dir = crate::tools::real_path(dir).with_context(|| format!("opening {}", dir.display()))?;
    if !dir.is_dir() {
        anyhow::bail!("{} is not a directory", dir.display());
    }
    Ok(dir)
}

pub fn create_temp_base_dir() -> Result<PathBuf> {
    use std::hash::{BuildHasher, Hasher};
    let root = std::env::temp_dir();
    for _ in 0..16 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.write_u32(std::process::id());
        let dir = root.join(format!("rhylo-{:012x}", h.finish() & 0xffff_ffff_ffff));
        match fs::create_dir(&dir) {
            Ok(()) => return prepare_base_dir(&dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("creating {}", dir.display())),
        }
    }
    anyhow::bail!("could not create a temporary base directory in {}", root.display())
}

impl Config {
    pub fn path() -> PathBuf {
        CONFIG_FILE.get().cloned().unwrap_or_else(|| config_dir().join("config.json"))
    }

    pub fn stamp() -> Option<(std::time::SystemTime, u64)> {
        let meta = fs::metadata(Self::path()).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }

    pub fn load() -> Result<Self> {
        let path = Self::path();
        match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text).with_context(|| format!("invalid config at {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    fn parse(text: &str) -> serde_json::Result<Self> {
        let raw: serde_json::Value = serde_json::from_str(text)?;
        let mut cfg: Self = serde_json::from_value(raw.clone())?;
        if raw["providers"]["spicyLyrics"].get("useOwnKey").is_none() {
            cfg.providers.spicy_lyrics.use_own_key = !cfg.providers.spicy_lyrics.api_key.trim().is_empty();
        }
        if raw["scroll"].get("smooth").is_none() {
            cfg.scroll.smooth = raw["scroll"]["animation"] == "smooth";
        }
        let checked = &mut cfg.providers.spicy_lyrics.checked_results;
        *checked = (*checked).clamp(*SPICY_CHECKED_RESULTS.start(), *SPICY_CHECKED_RESULTS.end());
        let keep = &mut cfg.providers.spicy_lyrics.keep_check_hours;
        *keep = if keep.is_finite() { keep.clamp(*SPICY_KEEP_CHECK_HOURS.start(), *SPICY_KEEP_CHECK_HOURS.end()) } else { 6.0 };
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, text)?;
        restrict_permissions(&tmp);
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[cfg(unix)]
fn restrict_permissions(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &std::path::Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_rhylo_preset() {
        assert_eq!(Preset::detect(&Config::default(), true), Some(Preset::Rhylo));
    }

    #[test]
    fn creates_missing_and_temporary_base_directories() {
        let root = std::env::temp_dir().join(format!("rhylo-base-test-{}", std::process::id()));
        let nested = root.join("a/b");
        let made = prepare_base_dir(&nested).unwrap();
        assert!(made.is_dir() && made.is_absolute());
        let temp = create_temp_base_dir().unwrap();
        assert!(temp.is_dir());
        assert!(temp.file_name().unwrap().to_string_lossy().starts_with("rhylo-"));
        let other = create_temp_base_dir().unwrap();
        assert_ne!(temp, other);
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir(&temp);
        let _ = fs::remove_dir(&other);
    }

    #[test]
    fn immersive_cover_reads_old_switches_and_new_modes() {
        let read = |v: &str| Config::parse(&format!(r#"{{"desktop": {{"immersiveCover": {v}}}}}"#)).unwrap().desktop.immersive_cover;
        assert_eq!(read("true"), ImmersiveCover::On);
        assert_eq!(read("false"), ImmersiveCover::Off);
        assert_eq!(read(r#""animated""#), ImmersiveCover::Animated);
        assert_eq!(Config::parse("{}").unwrap().desktop.immersive_cover, ImmersiveCover::Animated);
        assert!(serde_json::to_string(&ImmersiveCover::Animated).unwrap().contains("animated"));
        let expand = |v: &str| Config::parse(&format!(r#"{{"desktop": {{"expandImmersiveCover": {v}}}}}"#)).unwrap().desktop.expand_immersive_cover;
        assert_eq!(expand("true"), ImmersiveCover::On);
        assert_eq!(expand("false"), ImmersiveCover::Off);
        assert_eq!(expand(r#""animated""#), ImmersiveCover::Animated);
        assert_eq!(Config::parse("{}").unwrap().desktop.expand_immersive_cover, ImmersiveCover::Off);
        assert_eq!(Config::parse("{}").unwrap().desktop.animated_covers.expanded_shape, CoverShape::Square);
        let shape = Config::parse(r#"{"desktop": {"animatedCovers": {"expandedShape": "tall"}}}"#).unwrap();
        assert_eq!(shape.desktop.animated_covers.expanded_shape, CoverShape::Tall);
        assert!(Config::parse("{}").unwrap().desktop.immersive_vignette);
        assert!(!Config::parse(r#"{"desktop": {"immersiveVignette": false}}"#).unwrap().desktop.immersive_vignette);
    }

    #[test]
    fn logs_default_to_info_for_a_week() {
        let logs = Config::parse("{}").unwrap().logs;
        assert_eq!(logs.level, LogLevel::Info);
        assert_eq!(logs.keep(), Some(std::time::Duration::from_secs(7 * 86_400)));
        let set = Config::parse(r#"{"logs": {"level": "trace", "keepDays": 0}}"#).unwrap();
        assert_eq!(set.logs.level, LogLevel::Trace);
        assert_eq!(set.logs.keep(), None);
        assert_eq!(Preset::detect(&set, true), Some(Preset::Rhylo));
    }

    #[test]
    fn scroll_toggles_start_off_and_read_the_old_animation() {
        let read = |scroll: &str| {
            let s = Config::parse(&format!(r#"{{"scroll": {scroll}}}"#)).unwrap().scroll;
            (s.staggered, s.smooth, s.speed)
        };
        assert_eq!(read("{}"), (false, false, 1.0));
        assert_eq!(read(r#"{"animation": "staggered", "speed": 0.6}"#), (false, false, 0.6));
        assert_eq!(read(r#"{"animation": "smooth", "speed": 0.6}"#), (false, true, 0.6));
        assert_eq!(read(r#"{"animation": "smooth", "smooth": false, "staggered": true}"#), (true, false, 1.0));
        assert_eq!(read(r#"{"staggered": true, "smooth": true}"#), (true, true, 1.0));
        let saved = serde_json::to_value(Config::default()).unwrap();
        assert!(saved["scroll"].get("animation").is_none());
        assert_eq!(Config::parse("{}").unwrap().scroll.smooth, Config::default().scroll.smooth);
    }

    #[test]
    fn source_in_header_defaults_on_and_reads_off() {
        assert!(Config::parse("{}").unwrap().appearance.source_in_header);
        let off = Config::parse(r#"{"appearance": {"sourceInHeader": false}}"#).unwrap();
        assert!(!off.appearance.source_in_header);
        assert_eq!(Preset::detect(&off, true), Some(Preset::Rhylo));
    }

    #[test]
    fn clean_titles_defaults_on_and_reads_off() {
        assert!(Config::parse("{}").unwrap().appearance.clean_titles);
        let off = Config::parse(r#"{"appearance": {"cleanTitles": false}}"#).unwrap();
        assert!(!off.appearance.clean_titles);
        assert_eq!(Preset::detect(&off, true), Some(Preset::Rhylo));
    }

    #[test]
    fn presets_ignore_the_renderer_without_pixel_support() {
        let mut cfg = Config::default();
        cfg.appearance.renderer = Renderer::Cell;
        assert_eq!(Preset::detect(&cfg, true), None);
        assert_eq!(Preset::detect(&cfg, false), Some(Preset::Rhylo));
    }

    #[test]
    fn spicy_key_defaults_to_built_in_and_keeps_saved_keys() {
        let fresh = Config::parse("{}").unwrap();
        assert!(!fresh.providers.spicy_lyrics.use_own_key);
        let saved = Config::parse(r#"{"providers":{"spicyLyrics":{"apiKey":"sl_sk_old"}}}"#).unwrap();
        assert!(saved.providers.spicy_lyrics.use_own_key);
        let off = Config::parse(r#"{"providers":{"spicyLyrics":{"apiKey":"sl_sk_old","useOwnKey":false}}}"#).unwrap();
        assert!(!off.providers.spicy_lyrics.use_own_key);
        if !saved.providers.spicy_lyrics.key_from_env() {
            assert_eq!(saved.providers.spicy_lyrics.effective_key(), "sl_sk_old");
            assert_eq!(off.providers.spicy_lyrics.effective_key(), SPICY_PUBLIC_KEY);
            let mut empty = Config::default();
            empty.providers.spicy_lyrics.use_own_key = true;
            assert_eq!(empty.providers.spicy_lyrics.effective_key(), SPICY_PUBLIC_KEY);
        }
    }

    #[test]
    fn keeps_checked_results_in_range() {
        let checked = |n: i64| {
            Config::parse(&format!(r#"{{"providers":{{"spicyLyrics":{{"checkedResults":{n}}}}}}}"#))
                .unwrap()
                .providers
                .spicy_lyrics
                .checked_results
        };
        assert_eq!(checked(0), 1);
        assert_eq!(checked(7), 7);
        assert_eq!(checked(20), 20);
        assert_eq!(checked(500), 20);
        assert_eq!(Config::parse("{}").unwrap().providers.spicy_lyrics.checked_results, 5);
    }

    #[test]
    fn background_vocals_do_not_hold_the_scroll_in_older_configs() {
        let hold = |json: &str| Config::parse(json).unwrap().scroll.hold_background;
        assert!(!hold(r#"{"scroll":{"animation":"smooth","speed":1.5,"leadMs":100,"clickSeek":"words"}}"#));
        assert!(hold(r#"{"scroll":{"holdBackground":true}}"#));
    }

    #[test]
    fn presets_apply_and_are_detected() {
        let mut cfg = Config::default();
        cfg.providers.spicy_lyrics.api_key = "sl_sk_kept".into();
        cfg.sync.offset_ms = 120;
        Preset::SpicyLyrics.apply(&mut cfg);
        assert_eq!(Preset::detect(&cfg, true), Some(Preset::SpicyLyrics));
        assert_eq!(cfg.appearance.renderer, Renderer::Pixel);
        assert_eq!(cfg.appearance.syllable_spacing, SyllableSpacing::Separate);
        assert!(!cfg.scroll.staggered && !cfg.scroll.smooth);
        assert_eq!(cfg.scroll.lead_ms, 0);
        assert_eq!(cfg.appearance.font_scale, 2.2);
        assert!(cfg.appearance.glow);
        assert_eq!(cfg.providers.spicy_lyrics.api_key, "sl_sk_kept");
        assert_eq!(cfg.sync.offset_ms, 120);
        cfg.appearance.style = VisualStyle::Flow;
        assert_eq!(Preset::detect(&cfg, true), None);
        Preset::Rhylo.apply(&mut cfg);
        assert_eq!(Preset::detect(&cfg, true), Some(Preset::Rhylo));
    }
}
