use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::config::{
    Alignment, Background, COVER_CACHE_LIMITS_MB, COVER_LOOKUP_DAYS, ClickSeek, Config, CoverCache, CoverShape, FPS_LIMITS, GraphicsCard, HoverHighlight, ImmersiveCover, KEEP_LOG_DAYS, LogLevel, MatchTier, PlayerMode, Preset, Processor, Renderer, SPICY_CHECKED_RESULTS, SPICY_KEEP_CHECK_HOURS,
    SCENERY_LIMITS, SPICY_KEY_ENV, SQUARE_QUALITIES, Scenery, SceneryQuality, SongSide, SyllableSpacing, TALL_QUALITIES, ToastPosition, UNFOCUSED_LIMITS, VisualStyle, WindowLayout,
};
use crate::providers::cache::MAX_TTL_DAYS;
use crate::providers::{ordered_ids, provider_name};
use crate::ui::ndi_settings;
use crate::ui::settings_search::{self, Search};
use crate::ui::textedit::{Edit, TextEdit};

pub const PRESET_DESC: &str = "Changes the look in one go. Spicy Lyrics matches the Spicy Lyrics extension: real fonts with depth blur in the pixel renderer, an album-coloured gradient, glowing words and syllables that grow on their own. Rhylo is the default look.";
pub const CELL_PRESET_DESC: &str = "Changes the look in one go. Spicy Lyrics brings the Spicy Lyrics look to text: an album-coloured gradient and glowing words. Rhylo is the default look.";
pub const DESKTOP_PRESET_DESC: &str = "Changes the look in one go. Spicy Lyrics matches the Spicy Lyrics extension: glowing words and syllables that grow on their own. Rhylo is the default look.";

pub fn desktop_preset_item() -> Item {
    setting(PRESET_KEY, "Preset", DESKTOP_PRESET_DESC, Kind::Preset { pixel: false })
}

const PIXEL_ONLY: [&str; 7] = [
    "Renderer",
    "Cover art",
    "Syllable spacing",
    "Pixel frame rate",
    "Pixel font",
    "Pixel font weight",
    "Pixel font size",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    PickPlayer,
    ClearCache,
    ClearCovers,
    ResetDefaults,
    Onboarding,
    Update,
    ClearSpicyCheck,
    CopyLog,
    CopyPreviousLog,
    ClearLogs,
}

pub const UPDATES_SECTION: &str = "Updates";
pub const ANIMATED_COVERS_SECTION: &str = "Animated covers";
pub const CLEAR_COVERS_LABEL: &str = "Clear cover cache";
pub const PRESET_KEY: &str = "appearance.preset";
pub const UPDATE_LABEL: &str = "Rhylo update";

pub enum Kind {
    Toggle {
        get: fn(&Config) -> bool,
        set: fn(&mut Config, bool),
    },
    Choice {
        options: &'static [&'static str],
        get: fn(&Config) -> usize,
        set: fn(&mut Config, usize),
    },
    Number {
        min: f64,
        max: f64,
        step: f64,
        decimals: usize,
        unit: &'static str,
        get: fn(&Config) -> f64,
        set: fn(&mut Config, f64),
    },
    Text {
        get: fn(&Config) -> String,
        set: fn(&mut Config, String),
        secret: bool,
        placeholder: &'static str,
        folder: bool,
    },
    Provider(String),
    Preset {
        pixel: bool,
    },
    Action(SettingsAction),
    Info,
}

pub struct Item {
    pub key: &'static str,
    pub label: String,
    pub desc: String,
    pub kind: Kind,
}

pub struct Section {
    pub title: &'static str,
    pub items: Vec<Item>,
}

fn item(label: &str, desc: &str, kind: Kind) -> Item {
    setting("", label, desc, kind)
}

pub(super) fn setting(key: &'static str, label: &str, desc: &str, kind: Kind) -> Item {
    Item {
        key,
        label: label.into(),
        desc: desc.into(),
        kind,
    }
}

fn tolerance(key: &'static str, get: fn(&Config) -> f64, set: fn(&mut Config, f64)) -> Item {
    setting(
        key,
        "Duration tolerance",
        tolerance_desc(),
        Kind::Number {
            min: 0.5,
            max: 10.0,
            step: 0.5,
            decimals: 1,
            unit: "s",
            get,
            set,
        },
    )
}

fn tolerance_desc() -> &'static str {
    "How far a search result's length may differ from the playing track and still count as the same recording."
}

pub const DEFAULT_LIBRARY_LABEL: &str = "Default sync library location";

pub fn default_library_item() -> Item {
    setting(
        "providers.localLibrary.defaultDir",
        DEFAULT_LIBRARY_LABEL,
        if crate::front::desktop() {
            "The folder where you keep your sync files. Importing from a file starts there, so you only type the file name."
        } else {
            "The folder where you keep your sync files. Importing from a file starts there, so you only type the file name. Enter to edit, Tab completes folders, Ctrl-U clears."
        },
        Kind::Text {
            get: |c| c.providers.local_library.default_dir.clone(),
            set: |c, v| {
                let v = v.trim();
                c.providers.local_library.default_dir = if v == "/" { v.to_string() } else { v.trim_end_matches('/').to_string() };
            },
            secret: false,
            placeholder: "~/Music/syncs",
            folder: true,
        },
    )
}

pub fn provider_page(id: &str) -> Vec<Item> {
    match id {
        crate::providers::local::ID => vec![
            setting(
                "providers.localLibrary.enabled",
                "Enabled",
                if crate::front::desktop() {
                    "Use lyrics you added yourself. The Library button imports a file, a URL or the clipboard for the playing track."
                } else {
                    "Use lyrics you added yourself. Press L to open the library and import a file, a URL or the clipboard for the playing track."
                },
                Kind::Toggle {
                    get: |c| c.providers.is_enabled(crate::providers::local::ID),
                    set: |c, v| c.providers.set_enabled(crate::providers::local::ID, v),
                },
            ),
            setting(
                "providers.localLibrary.prioritize",
                "Prioritize local library",
                "When a saved sync clearly matches the playing song, use it over the providers below the local library in the priority list, even if they have a better sync. Providers above it still win when they have a better sync.",
                Kind::Toggle {
                    get: |c| c.providers.local_library.prioritize,
                    set: |c, v| c.providers.local_library.prioritize = v,
                },
            ),
            default_library_item(),
            setting(
                "providers.localLibrary.durationToleranceSecs",
                "Duration tolerance",
                "Lyrics saved for another copy of a song, such as the same track in a different player, are used when the title and artist match and the length differs by at most this much.",
                Kind::Number {
                    min: 0.5,
                    max: 10.0,
                    step: 0.5,
                    decimals: 1,
                    unit: "s",
                    get: |c| c.providers.local_library.duration_tolerance_secs,
                    set: |c, v| c.providers.local_library.duration_tolerance_secs = v,
                },
            ),
            item(
                "Formats",
                "LRC and enhanced LRC, TTML (Apple Music and AMLL), SRT, WebVTT, ASS/SSA, SBV, SAMI, JSON (Spotify, LRCLIB and Apple Music) and plain text. The format is detected automatically.",
                Kind::Info,
            ),
            item(
                "Storage",
                &format!(
                    "Saved lyrics and the library index live in {}. Lyrics that check for changes re-read their file or URL every time they load and fall back to the saved copy.",
                    crate::library::Library::default().dir().display()
                ),
                Kind::Info,
            ),
        ],
        crate::providers::spicy::ID => vec![
            setting(
                "providers.spicyLyrics.enabled",
                "Enabled",
                "Use Spicy Lyrics. It returns community syncs first, then Apple Music and Spotify syncs.",
                Kind::Toggle {
                    get: |c| c.providers.is_enabled(crate::providers::spicy::ID),
                    set: |c, v| c.providers.set_enabled(crate::providers::spicy::ID, v),
                },
            ),
            setting(
                "providers.spicyLyrics.useOwnKey",
                "Use your own key",
                "Off: Spicy Lyrics works out of the box with Rhylo's built-in key, shared by everyone. On: uses the API key below, with a rate limit of its own. Entering a key turns this on.",
                Kind::Toggle {
                    get: |c| c.providers.spicy_lyrics.use_own_key,
                    set: |c, v| c.providers.spicy_lyrics.use_own_key = v,
                },
            ),
            setting(
                "providers.spicyLyrics.apiKey",
                "API key",
                &format!(
                    "Optional. Secret key from developers.spicylyrics.org → Dashboard → Applications, used when Use your own key is on. Stored in {}. The {SPICY_KEY_ENV} environment variable overrides it, even when Use your own key is off.",
                    Config::path().display()
                ),
                Kind::Text {
                    get: |c| c.providers.spicy_lyrics.api_key.clone(),
                    set: |c, v| {
                        c.providers.spicy_lyrics.api_key = v.trim().to_string();
                        if !c.providers.spicy_lyrics.api_key.is_empty() {
                            c.providers.spicy_lyrics.use_own_key = true;
                        }
                    },
                    secret: true,
                    placeholder: "sl_sk_…",
                    folder: false,
                },
            ),
            setting(
                "providers.spicyLyrics.minTier",
                "Auto-match",
                "When the player gives no Spotify id, the worst search match Spicy Lyrics may pick on its own. A different version of a song has different timings, so exact is safest.",
                Kind::Choice {
                    options: &["Exact", "Likely", "Version", "Other artist", "Related"],
                    get: |c| MatchTier::ALL.iter().position(|t| *t == c.providers.spicy_lyrics.min_tier).unwrap_or(0),
                    set: |c, i| c.providers.spicy_lyrics.min_tier = MatchTier::ALL[i.min(4)],
                },
            ),
            setting(
                "providers.spicyLyrics.checkResults",
                "Check results",
                "Spicy Lyrics' search finds tracks, not lyrics. On: the sync picker asks for the lyrics of the first results (see Results to check) and only lists those that have them. Off: lists every result, even ones without lyrics, using a single request.",
                Kind::Toggle {
                    get: |c| c.providers.spicy_lyrics.check_results,
                    set: |c, v| c.providers.spicy_lyrics.check_results = v,
                },
            ),
            setting(
                "providers.spicyLyrics.checkedResults",
                "Results to check",
                "How many search results Check results asks lyrics for. Each one is a request against the rate limit of the key in use, whether that's the shared built-in key or your own, and the rest are not listed.",
                Kind::Number {
                    min: *SPICY_CHECKED_RESULTS.start() as f64,
                    max: *SPICY_CHECKED_RESULTS.end() as f64,
                    step: 1.0,
                    decimals: 0,
                    unit: "",
                    get: |c| c.providers.spicy_lyrics.checked_results as f64,
                    set: |c, v| c.providers.spicy_lyrics.checked_results = v as u32,
                },
            ),
            setting(
                "providers.spicyLyrics.keepCheckHours",
                "Keep check for",
                "Only matters once Spicy Lyrics requires its SDK. How long Rhylo keeps a passed check after the last Spicy Lyrics request. Its helper idles at about 50 MB until then; once it stops, the next song may ask for a new check. A check lasts 6 h at most.",
                Kind::Number {
                    min: *SPICY_KEEP_CHECK_HOURS.start(),
                    max: *SPICY_KEEP_CHECK_HOURS.end(),
                    step: 0.25,
                    decimals: 2,
                    unit: " h",
                    get: |c| c.providers.spicy_lyrics.keep_check_hours,
                    set: |c, v| c.providers.spicy_lyrics.keep_check_hours = v,
                },
            ),
            item(
                "Clear check",
                "Forget Spicy Lyrics' passed check: stops its helper and deletes the helper's saved data and cookies. The next Spicy Lyrics request asks for a new check.",
                Kind::Action(SettingsAction::ClearSpicyCheck),
            ),
            item(
                "Lookups",
                "By Spotify id when the player exposes one (Spotify, spotifast), otherwise by searching title, artist, album and length.",
                Kind::Info,
            ),
            item(
                "Credits",
                "The provider and source are shown in the track header, or under the lyrics when the header is hidden. Community syncs also credit and link the people who made them, on one line under the lyrics.",
                Kind::Info,
            ),
            item(
                "Verification",
                if cfg!(windows) {
                    "When Spicy Lyrics only accepts its client SDK, Rhylo runs it in a small web view (Microsoft Edge WebView2) in the background. When it needs a click, the box shows up in a Quick check dialog. The helper stops after Keep check for and as soon as Spicy Lyrics is turned off. Secret keys (sl_sk_) never need it."
                } else {
                    "When Spicy Lyrics only accepts its client SDK, Rhylo runs it in a small built-in web view (WebKitGTK) in the background. When it needs a click, the desktop app shows the box in a Quick check dialog; the terminal and the widget open a small verification window. The helper stops after Keep check for and as soon as Spicy Lyrics is turned off. Secret keys (sl_sk_) never need it."
                },
                Kind::Info,
            ),
            item(
                "Privacy",
                "Rhylo uses the Spicy Lyrics SDK. Its frame receives your IP address and technical details of your browser and connection and passes them to Cloudflare Turnstile to check that a person is using Rhylo. See the SDK Privacy Notice: https://developers.spicylyrics.org/privacy/sdk",
                Kind::Info,
            ),
        ],
        crate::providers::lrcred::ID => vec![
            setting(
                "providers.lrcRed.enabled",
                "Enabled",
                "Use lrc.red: tens of millions of tracks, many word-synced, with duets and background vocals. No key needed.",
                Kind::Toggle {
                    get: |c| c.providers.is_enabled(crate::providers::lrcred::ID),
                    set: |c, v| c.providers.set_enabled(crate::providers::lrcred::ID, v),
                },
            ),
            tolerance(
                "providers.lrcRed.durationToleranceSecs",
                |c| c.providers.lrc_red.duration_tolerance_secs,
                |c, v| c.providers.lrc_red.duration_tolerance_secs = v,
            ),
            item(
                "Lookups",
                "By ISRC when the player exposes one, otherwise by searching title and artist. Only exact matches are picked automatically.",
                Kind::Info,
            ),
            item("Credits", "lrc.red is credited and linked under the lyrics, as its terms require.", Kind::Info),
        ],
        crate::providers::unison::ID => vec![
            setting(
                "providers.unison.enabled",
                "Enabled",
                "Use Better Lyrics' Unison: a free, public database of community-synced lyrics, many word-synced. No key needed.",
                Kind::Toggle {
                    get: |c| c.providers.is_enabled(crate::providers::unison::ID),
                    set: |c, v| c.providers.set_enabled(crate::providers::unison::ID, v),
                },
            ),
            tolerance(
                "providers.unison.durationToleranceSecs",
                |c| c.providers.unison.duration_tolerance_secs,
                |c, v| c.providers.unison.duration_tolerance_secs = v,
            ),
            item(
                "Lookups",
                "By searching title and artist. Only exact matches are picked automatically, preferring the best sync.",
                Kind::Info,
            ),
            item(
                "Credits",
                "\"Lyrics from Unison · submitted by …\" is shown under the lyrics, linking to the song page and the submitter's profile, as Unison requires. Follow the song link to vote on, report or fix a sync.",
                Kind::Info,
            ),
        ],
        crate::providers::lrcmux::ID => vec![
            setting(
                "providers.lrcmux.enabled",
                "Enabled",
                "Use lrcmux: a free lyrics API that gathers word- and line-synced lyrics from Deezer, KuGou and YouTube Music. No key needed.",
                Kind::Toggle {
                    get: |c| c.providers.is_enabled(crate::providers::lrcmux::ID),
                    set: |c, v| c.providers.set_enabled(crate::providers::lrcmux::ID, v),
                },
            ),
            tolerance(
                "providers.lrcmux.durationToleranceSecs",
                |c| c.providers.lrcmux.duration_tolerance_secs,
                |c, v| c.providers.lrcmux.duration_tolerance_secs = v,
            ),
            item(
                "Lookups",
                "By searching title, artist, album and length; lrcmux picks the best sync among its sources. Choosing a sync lists one result per source.",
                Kind::Info,
            ),
            item(
                "Credits",
                "The source lrcmux got the lyrics from, such as Deezer, is shown in the track header next to lrcmux.",
                Kind::Info,
            ),
        ],
        crate::providers::lrclib::ID => vec![
            setting(
                "providers.lrclib.enabled",
                "Enabled",
                "Use LRCLIB: a free, open lyrics database with line-synced and some word-synced lyrics. No key needed.",
                Kind::Toggle {
                    get: |c| c.providers.is_enabled(crate::providers::lrclib::ID),
                    set: |c, v| c.providers.set_enabled(crate::providers::lrclib::ID, v),
                },
            ),
            tolerance(
                "providers.lrclib.durationToleranceSecs",
                |c| c.providers.lrclib.duration_tolerance_secs,
                |c, v| c.providers.lrclib.duration_tolerance_secs = v,
            ),
            item(
                "Lookups",
                "By title, artist, album and length, falling back to a search. Requests are spaced out to respect LRCLIB's limits.",
                Kind::Info,
            ),
        ],
        _ => Vec::new(),
    }
}

const TERMINAL_ONLY: [&str; 12] = [
    "Preset",
    "Renderer",
    "Background",
    "Line gap",
    "Depth dimming",
    "Frame rate",
    "Pixel frame rate",
    "Pixel font",
    "Pixel font weight",
    "Pixel font size",
    "Syllable spacing",
    "Mouse",
];

const DESKTOP_ONLY: [&str; 5] = ["Hover highlight", "Cover caching", "Cover cache size", "Remember missing covers for", CLEAR_COVERS_LABEL];

fn desktop_sections() -> Vec<Section> {
    let mut secs = window_sections();
    if ndi_settings::SUPPORTED
        && let Some(s) = secs.iter_mut().find(|s| s.title == ndi_settings::AFTER)
    {
        s.items.push(ndi_settings::switch());
    }
    secs
}

fn window_sections() -> Vec<Section> {
    vec![
        Section {
            title: "Scenery",
            items: vec![
                setting(
                    "desktop.scenery",
                    "Background",
                    "Drift lets the album's colours float slowly behind the lyrics. Still is a calm gradient of the same colours. Solid uses one colour.",
                    Kind::Choice {
                        options: &["Drift", "Still", "Solid"],
                        get: |c| match c.desktop.scenery {
                            Scenery::Drift => 0,
                            Scenery::Still => 1,
                            Scenery::Solid => 2,
                        },
                        set: |c, i| {
                            c.desktop.scenery = match i {
                                0 => Scenery::Drift,
                                1 => Scenery::Still,
                                _ => Scenery::Solid,
                            }
                        },
                    },
                ),
                setting(
                    "desktop.sceneryMotion",
                    "Motion",
                    "How fast the colours move in Drift. 0 holds them still. The drift rests while the music is paused.",
                    Kind::Number {
                        min: 0.0,
                        max: 3.0,
                        step: 0.1,
                        decimals: 1,
                        unit: "×",
                        get: |c| c.desktop.scenery_motion as f64,
                        set: |c, v| c.desktop.scenery_motion = v as f32,
                    },
                ),
                setting(
                    "desktop.sceneryVibrance",
                    "Vibrance",
                    "How saturated the album colours are. 0 turns them grey.",
                    Kind::Number {
                        min: 0.0,
                        max: 1.0,
                        step: 0.05,
                        decimals: 2,
                        unit: "",
                        get: |c| c.desktop.scenery_vibrance as f64,
                        set: |c, v| c.desktop.scenery_vibrance = v as f32,
                    },
                ),
                setting(
                    "desktop.sceneryDim",
                    "Dim",
                    "Darkens the background so the lyrics stand out.",
                    Kind::Number {
                        min: 0.0,
                        max: 0.9,
                        step: 0.05,
                        decimals: 2,
                        unit: "",
                        get: |c| c.desktop.scenery_dim as f64,
                        set: |c, v| c.desktop.scenery_dim = v as f32,
                    },
                ),
                setting(
                    "desktop.glassBlur",
                    "Glass blur",
                    "How strongly the frosted panels (settings, dialogs, the tour) blur what is behind them.",
                    Kind::Number {
                        min: 0.0,
                        max: 1.0,
                        step: 0.05,
                        decimals: 2,
                        unit: "",
                        get: |c| c.desktop.glass_blur as f64,
                        set: |c, v| c.desktop.glass_blur = v as f32,
                    },
                ),
                setting(
                    "desktop.windowOpacity",
                    "Window opacity",
                    "Below 1 the window turns see-through, and compositors such as Hyprland blur whatever is behind it.",
                    Kind::Number {
                        min: 0.2,
                        max: 1.0,
                        step: 0.05,
                        decimals: 2,
                        unit: "",
                        get: |c| c.desktop.window_opacity as f64,
                        set: |c, v| c.desktop.window_opacity = v as f32,
                    },
                ),
                setting(
                    "desktop.immersiveCover",
                    "Immersive album cover",
                    "In the side-by-side layout the cover fills its whole side of the window and melts into the background, with the song details resting on it. Animated only does this for albums with an animated cover.",
                    Kind::Choice {
                        options: &["Off", "Animated only", "On"],
                        get: |c| ImmersiveCover::ALL.iter().position(|m| *m == c.desktop.immersive_cover).unwrap_or(1),
                        set: |c, i| c.desktop.immersive_cover = ImmersiveCover::ALL[i.min(2)],
                    },
                ),
                setting(
                    "desktop.expandImmersiveCover",
                    "Expand immersive cover",
                    "While the immersive album cover shows, the window splits evenly between the cover and the lyrics instead of 40/60, giving the cover more room. Animated only does this for albums with an animated cover.",
                    Kind::Choice {
                        options: &["Off", "Animated only", "On"],
                        get: |c| ImmersiveCover::ALL.iter().position(|m| *m == c.desktop.expand_immersive_cover).unwrap_or(0),
                        set: |c, i| c.desktop.expand_immersive_cover = ImmersiveCover::ALL[i.min(2)],
                    },
                ),
                setting(
                    "desktop.immersiveVignette",
                    "Immersive cover vignette",
                    "Darkens the immersive album cover towards the window edges.",
                    Kind::Toggle {
                        get: |c| c.desktop.immersive_vignette,
                        set: |c, v| c.desktop.immersive_vignette = v,
                    },
                ),
            ],
        },
        Section {
            title: "Window",
            items: vec![
                setting(
                    "desktop.layout",
                    "Layout",
                    "Auto puts the song beside the lyrics in windows wider than 1080 pixels and above them in narrower ones. Side by side and stacked keep one layout.",
                    Kind::Choice {
                        options: &["Auto", "Side by side", "Stacked"],
                        get: |c| match c.desktop.layout {
                            WindowLayout::Auto => 0,
                            WindowLayout::Side => 1,
                            WindowLayout::Stacked => 2,
                        },
                        set: |c, i| {
                            c.desktop.layout = match i {
                                1 => WindowLayout::Side,
                                2 => WindowLayout::Stacked,
                                _ => WindowLayout::Auto,
                            }
                        },
                    },
                ),
                setting(
                    "desktop.songSide",
                    "Song side",
                    "Which side of the window holds the cover and song details when they sit beside the lyrics.",
                    Kind::Choice {
                        options: &["Left", "Right"],
                        get: |c| (c.desktop.song_side == SongSide::Right) as usize,
                        set: |c, i| c.desktop.song_side = if i == 1 { SongSide::Right } else { SongSide::Left },
                    },
                ),
                setting(
                    "desktop.toastPosition",
                    "Notification position",
                    "Where short messages such as \"Copied\" or sync changes appear. They move aside so they never cover the controls.",
                    Kind::Choice {
                        options: &["Top", "Bottom", "Top left", "Top right", "Bottom left", "Bottom right"],
                        get: |c| ToastPosition::ALL.iter().position(|p| *p == c.desktop.toast_position).unwrap_or(1),
                        set: |c, i| c.desktop.toast_position = ToastPosition::ALL[i.min(5)],
                    },
                ),
                setting(
                    "desktop.textSize",
                    "Lyrics size",
                    "Size of the lyrics in points. The interface follows your display scale.",
                    Kind::Number {
                        min: 18.0,
                        max: 96.0,
                        step: 1.0,
                        decimals: 0,
                        unit: "pt",
                        get: |c| c.desktop.text_size as f64,
                        set: |c, v| c.desktop.text_size = v as f32,
                    },
                ),
                setting(
                    "desktop.fontFamily",
                    "Lyrics font",
                    "Font family for the lyrics. Empty picks a clean sans-serif font that is installed.",
                    Kind::Text {
                        get: |c| c.desktop.font_family.clone(),
                        set: |c, v| c.desktop.font_family = v.trim().to_string(),
                        secret: false,
                        placeholder: "Inter",
                        folder: false,
                    },
                ),
                setting(
                    "desktop.uiFontFamily",
                    "Interface font",
                    "Font family for menus, dialogs, the track header and the status bar. Empty uses Poppins, which comes with Rhylo.",
                    Kind::Text {
                        get: |c| c.desktop.ui_font_family.clone(),
                        set: |c, v| c.desktop.ui_font_family = v.trim().to_string(),
                        secret: false,
                        placeholder: "Poppins",
                        folder: false,
                    },
                ),
                setting(
                    "desktop.fontWeight",
                    "Lyrics font weight",
                    "Weight of the lyrics: 100 is thin, 400 regular, 700 bold, 900 black.",
                    Kind::Number {
                        min: 100.0,
                        max: 900.0,
                        step: 100.0,
                        decimals: 0,
                        unit: "",
                        get: |c| c.desktop.font_weight as f64,
                        set: |c, v| c.desktop.font_weight = v as u16,
                    },
                ),
                setting(
                    "desktop.depthBlur",
                    "Depth of field",
                    "Lines further from the one being sung drift slightly out of focus.",
                    Kind::Toggle {
                        get: |c| c.desktop.depth_blur,
                        set: |c, v| c.desktop.depth_blur = v,
                    },
                ),
                setting(
                    "desktop.animationSpeed",
                    "Animation speed",
                    "Speed of the interface animations: menus, dialogs, hovers and the background fade. The lyrics follow Settings → Scrolling. Higher is faster.",
                    Kind::Number {
                        min: 0.25,
                        max: 3.0,
                        step: 0.05,
                        decimals: 2,
                        unit: "×",
                        get: |c| c.desktop.animation_speed as f64,
                        set: |c, v| c.desktop.animation_speed = v as f32,
                    },
                ),
                setting(
                    "desktop.startFullscreen",
                    "Start in fullscreen",
                    "Open the window in fullscreen. F11 switches at any time.",
                    Kind::Toggle {
                        get: |c| c.desktop.start_fullscreen,
                        set: |c, v| c.desktop.start_fullscreen = v,
                    },
                ),
                setting(
                    "desktop.hideCursor",
                    "Hide idle pointer",
                    "In fullscreen, hide the pointer after a few seconds without moving the mouse.",
                    Kind::Toggle {
                        get: |c| c.desktop.hide_cursor,
                        set: |c, v| c.desktop.hide_cursor = v,
                    },
                ),
                setting(
                    "desktop.statusStyle",
                    "Style switch",
                    "Show a Rise / Flow switch in the status bar.",
                    Kind::Toggle {
                        get: |c| c.desktop.status_style,
                        set: |c, v| c.desktop.status_style = v,
                    },
                ),
                setting(
                    "desktop.statusVocals",
                    "Background vocals button",
                    "Show a button in the status bar that hides or shows background vocals when the song has them.",
                    Kind::Toggle {
                        get: |c| c.desktop.status_vocals,
                        set: |c, v| c.desktop.status_vocals = v,
                    },
                ),
                setting(
                    "desktop.showVolume",
                    "Volume slider",
                    "Show a volume slider with the playback controls when the player lets Rhylo change its volume.",
                    Kind::Toggle {
                        get: |c| c.desktop.show_volume,
                        set: |c, v| c.desktop.show_volume = v,
                    },
                ),
            ],
        },
        Section {
            title: "Performance",
            items: vec![
                setting(
                    "desktop.maxFps",
                    "Frame rate limit",
                    "Display follows the screen's refresh rate. A higher limit draws more frames than the screen shows, so what you see is always the newest one, at the cost of more power. A lower limit saves power.",
                    Kind::Choice {
                        options: &["Display", "30 fps", "60 fps", "75 fps", "90 fps", "120 fps", "144 fps", "165 fps", "240 fps", "300 fps", "360 fps"],
                        get: |c| fps_choice(&FPS_LIMITS, c.desktop.max_fps),
                        set: |c, i| c.desktop.max_fps = FPS_LIMITS[i.min(FPS_LIMITS.len() - 1)],
                    },
                ),
                setting(
                    "desktop.unfocusedFps",
                    "Limit when unfocused",
                    "A lower frame rate while another window has the focus. Fullscreen always runs at the full rate.",
                    Kind::Choice {
                        options: &["No limit", "5 fps", "15 fps", "30 fps", "60 fps", "120 fps"],
                        get: |c| fps_choice(&UNFOCUSED_LIMITS, c.desktop.unfocused_fps),
                        set: |c, i| c.desktop.unfocused_fps = UNFOCUSED_LIMITS[i.min(UNFOCUSED_LIMITS.len() - 1)],
                    },
                ),
                setting(
                    "desktop.allowTearing",
                    "Allow tearing",
                    "Show each frame the moment it is ready, even halfway through a screen refresh. The lowest delay, but a cut line may show. Only matters when the frame rate limit is above the screen's refresh rate.",
                    Kind::Toggle {
                        get: |c| c.desktop.allow_tearing,
                        set: |c, v| c.desktop.allow_tearing = v,
                    },
                ),
                setting(
                    "desktop.lyricsRenderer",
                    "Draw lyrics on",
                    "GPU is the smoothest and leaves the processor almost idle. CPU draws the lyrics on the processor and only uses the graphics card to put the window together, for when the graphics card is the busy one.",
                    Kind::Choice {
                        options: &["GPU", "CPU"],
                        get: |c| (c.desktop.lyrics_renderer == Processor::Cpu) as usize,
                        set: |c, i| c.desktop.lyrics_renderer = if i == 0 { Processor::Gpu } else { Processor::Cpu },
                    },
                ),
                setting(
                    "desktop.graphicsCard",
                    "Graphics card",
                    &format!("Automatic uses the card your screen is plugged into. Takes effect the next time Rhylo starts.{}", crate::desktop::gpu::cards()),
                    Kind::Choice {
                        options: &["Automatic", "Integrated", "Dedicated"],
                        get: |c| GraphicsCard::ALL.iter().position(|g| *g == c.desktop.graphics_card).unwrap_or(0),
                        set: |c, i| c.desktop.graphics_card = GraphicsCard::ALL[i.min(2)],
                    },
                ),
                setting(
                    "desktop.sceneryQuality",
                    "Background quality",
                    "The resolution the background colours are drawn at. They are so soft that Balanced looks the same as Full. Low is the lightest on the graphics card.",
                    Kind::Choice {
                        options: &["Low", "Balanced", "Full"],
                        get: |c| SceneryQuality::ALL.iter().position(|q| *q == c.desktop.scenery_quality).unwrap_or(1),
                        set: |c, i| c.desktop.scenery_quality = SceneryQuality::ALL[i.min(2)],
                    },
                ),
                setting(
                    "desktop.sceneryFps",
                    "Background frame rate",
                    "Redraw the drifting background less often than the lyrics to save power.",
                    Kind::Choice {
                        options: &["Every frame", "15 fps", "30 fps", "60 fps"],
                        get: |c| fps_choice(&SCENERY_LIMITS, c.desktop.scenery_fps),
                        set: |c, i| c.desktop.scenery_fps = SCENERY_LIMITS[i.min(SCENERY_LIMITS.len() - 1)],
                    },
                ),
                setting(
                    "desktop.pauseHidden",
                    "Pause when hidden",
                    "Stop drawing and playing animated covers while the window is on another workspace or fully covered. The music is not affected.",
                    Kind::Toggle {
                        get: |c| c.desktop.pause_hidden,
                        set: |c, v| c.desktop.pause_hidden = v,
                    },
                ),
                setting(
                    "desktop.showPerformance",
                    "Performance overlay",
                    "Show frame rate, frame times, rendering and system usage in a box in the top corner next to the song. F3 toggles it at any time.",
                    Kind::Toggle {
                        get: |c| c.desktop.show_performance,
                        set: |c, v| c.desktop.show_performance = v,
                    },
                ),
            ],
        },
        Section {
            title: ANIMATED_COVERS_SECTION,
            items: vec![
                setting(
                    "desktop.animatedCovers.enabled",
                    "Animated covers",
                    "Play the album's motion artwork from Apple Music in place of the still cover when it has one. Needs ffmpeg.",
                    Kind::Toggle {
                        get: |c| c.desktop.animated_covers.enabled,
                        set: |c, v| c.desktop.animated_covers.enabled = v,
                    },
                ),
                setting(
                    "desktop.animatedCovers.immersiveOnly",
                    "Only in immersive",
                    "Play animated covers only where the immersive album cover can show them, in the side-by-side layout. The stacked layout keeps the still cover.",
                    Kind::Toggle {
                        get: |c| c.desktop.animated_covers.immersive_only,
                        set: |c, v| c.desktop.animated_covers.immersive_only = v,
                    },
                ),
                setting(
                    "desktop.animatedCovers.playWhenPaused",
                    "Play while paused",
                    "Keep the animated cover moving when the song is paused. When off, the cover stops with the music.",
                    Kind::Toggle {
                        get: |c| c.desktop.animated_covers.play_when_paused,
                        set: |c, v| c.desktop.animated_covers.play_when_paused = v,
                    },
                ),
                setting(
                    "desktop.animatedCovers.squareQuality",
                    "Cover quality",
                    "Resolution of the square cover. The two largest only come as HEVC, which takes more processing power to play.",
                    Kind::Choice {
                        options: &["486x486", "768x768", "960x960", "1080x1080", "1920x1920", "2160x2160"],
                        get: |c| nearest(&SQUARE_QUALITIES, c.desktop.animated_covers.square_quality),
                        set: |c, i| c.desktop.animated_covers.square_quality = SQUARE_QUALITIES[i.min(5)],
                    },
                ),
                setting(
                    "desktop.animatedCovers.tallQuality",
                    "Immersive cover quality",
                    "Resolution of the tall cover used by the immersive album cover. The two largest only come as HEVC, which takes more processing power to play.",
                    Kind::Choice {
                        options: &["486x648", "664x886", "830x1108", "1080x1440", "1662x2216", "2048x2732"],
                        get: |c| nearest(&TALL_QUALITIES.map(|(_, h)| h), c.desktop.animated_covers.tall_quality),
                        set: |c, i| c.desktop.animated_covers.tall_quality = TALL_QUALITIES[i.min(5)].1,
                    },
                ),
                setting(
                    "desktop.animatedCovers.expandedShape",
                    "Expanded cover shape",
                    "Which animated cover the expanded immersive cover plays. Square fills the wider half better, Tall keeps the immersive cover's usual video.",
                    Kind::Choice {
                        options: &["Square", "Tall"],
                        get: |c| (c.desktop.animated_covers.expanded_shape == CoverShape::Tall) as usize,
                        set: |c, i| c.desktop.animated_covers.expanded_shape = if i == 1 { CoverShape::Tall } else { CoverShape::Square },
                    },
                ),
            ],
        },
    ]
}

pub(super) fn nearest(options: &[u32], value: u32) -> usize {
    options
        .iter()
        .enumerate()
        .min_by_key(|(_, o)| o.abs_diff(value))
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn fps_choice(options: &[u32], value: u32) -> usize {
    if value == 0 { 0 } else { nearest(&options[1..], value) + 1 }
}

pub fn sections(cfg: &Config, pixel: bool) -> Vec<Section> {
    sections_for(cfg, pixel, crate::front::desktop())
}

pub fn sections_for(cfg: &Config, pixel: bool, desktop: bool) -> Vec<Section> {
    let mut secs = all_sections(cfg, pixel);
    if desktop {
        for s in &mut secs {
            s.items.retain(|i| !TERMINAL_ONLY.contains(&i.label.as_str()));
            for i in &mut s.items {
                match i.label.as_str() {
                    "Cover art" => i.desc = "Show the album cover next to the lyrics.".into(),
                    "Track header" => i.desc = "Cover, title, artist, album and the sync source beside or above the lyrics.".into(),
                    "Source in header" => i.desc = "Shows where the lyrics came from under the artist instead of at the end of the lyrics.".into(),
                    "Progress bar" => i.desc = "Song position with a bar you can click and drag to seek.".into(),
                    "Status bar" => {
                        i.desc = "Player, display switches, offset, Syncs, Library, Settings and fullscreen along the bottom of the window. Hidden in fullscreen; F11 or a double-click leaves it.".into()
                    }
                    "Seek step" => i.desc = "How far the ← and → keys seek.".into(),
                    "Global offset" => i.desc = "Shifts every song's lyrics. Positive shows lines earlier. Per-track offsets add to this.".into(),
                    "Click to seek" => {
                        i.desc = "Clicking the lyrics jumps the song there: to the start of the line, or to the clicked word when the sync has word timings. Needs playback controls.".into()
                    }
                    _ if matches!(i.kind, Kind::Provider(_)) => {
                        i.desc = "Click to open this provider's settings. The switch turns it on or off and the arrows change its priority: lyrics come from the first provider that has them.".into()
                    }
                    "Album art theming" => i.desc = "Colour the background and accents from the album cover. Off uses Rhylo's own colours.".into(),
                    "Glow" => i.desc = "Words light up with a soft glow in the album's accent colour as they are sung.".into(),
                    "Contrast" => i.desc = "Multiplies how bright the lines that are not being sung are.".into(),
                    "Fade sung lines" => i.desc = "Lines fade away once they are sung.".into(),
                    "Emphasis on held words" => i.desc = "Words held for a second or more send a wave through their letters and glow.".into(),
                    _ => {}
                }
            }
        }
        let at = secs.iter().position(|s| s.title == "Appearance").map(|i| i + 1).unwrap_or(secs.len());
        secs.splice(at..at, desktop_sections());
        if ndi_settings::SUPPORTED && cfg.ndi.enabled {
            let at = secs.iter().position(|s| s.title == ndi_settings::AFTER).map_or(secs.len(), |i| i + 1);
            secs.insert(at, ndi_settings::section(cfg));
        }
        return secs;
    }
    for s in &mut secs {
        s.items.retain(|i| !DESKTOP_ONLY.contains(&i.label.as_str()));
    }
    if !pixel {
        for s in &mut secs {
            s.items.retain(|i| !PIXEL_ONLY.contains(&i.label.as_str()));
            for i in &mut s.items {
                if i.label == "Frame rate" {
                    i.desc = "Animation frame rate.".into();
                }
            }
        }
    }
    secs
}

fn all_sections(cfg: &Config, pixel: bool) -> Vec<Section> {
    let providers: Vec<Item> = ordered_ids(cfg)
        .into_iter()
        .map(|id| {
            let name = provider_name(&id).to_string();
            item(
                &name,
                "Enter opens this provider's settings. Space turns it on or off. Shift+↑/↓ or K/J changes its priority: lyrics come from the first provider that has them.",
                Kind::Provider(id),
            )
        })
        .collect();

    vec![
        Section {
            title: "Providers",
            items: providers,
        },
        Section {
            title: "Player",
            items: vec![
                setting(
                    "player.mode",
                    "Follow",
                    "Auto follows whichever player is playing, preferring the list below. Fixed only follows the process named below.",
                    Kind::Choice {
                        options: &["Auto", "Fixed process"],
                        get: |c| (c.player.mode == PlayerMode::Fixed) as usize,
                        set: |c, i| c.player.mode = if i == 1 { PlayerMode::Fixed } else { PlayerMode::Auto },
                    },
                ),
                setting(
                    "player.target",
                    "Fixed player",
                    crate::player::words::TARGET,
                    Kind::Text {
                        get: |c| c.player.target.clone(),
                        set: |c, v| c.player.target = v.trim().to_string(),
                        secret: false,
                        placeholder: "spotifast",
                        folder: false,
                    },
                ),
                item(
                    "Pick a running player…",
                    crate::player::words::RUNNING,
                    Kind::Action(SettingsAction::PickPlayer),
                ),
                setting(
                    "player.preferred",
                    "Preferred players",
                    "Comma-separated, in order. Used by auto mode when several players are playing.",
                    Kind::Text {
                        get: |c| c.player.preferred.join(", "),
                        set: |c, v| {
                            c.player.preferred = v
                                .split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect()
                        },
                        secret: false,
                        placeholder: "spotifast, spotify",
                        folder: false,
                    },
                ),
                setting(
                    "player.pollIntervalMs",
                    "Position poll interval",
                    "How often the playback position is re-read from the player. Between reads it is extrapolated.",
                    Kind::Number {
                        min: 100.0,
                        max: 5000.0,
                        step: 100.0,
                        decimals: 0,
                        unit: "ms",
                        get: |c| c.player.poll_interval_ms as f64,
                        set: |c, v| c.player.poll_interval_ms = v as u64,
                    },
                ),
            ],
        },
        Section {
            title: "Appearance",
            items: vec![
                setting(
                    PRESET_KEY,
                    "Preset",
                    if pixel { PRESET_DESC } else { CELL_PRESET_DESC },
                    Kind::Preset { pixel },
                ),
                setting(
                    "appearance.renderer",
                    "Renderer",
                    "Cell draws with terminal text. Pixel draws real fonts with blur, scale and glow through the kitty graphics protocol (kitty, Ghostty, WezTerm).",
                    Kind::Choice {
                        options: &["Cell", "Pixel"],
                        get: |c| (c.appearance.renderer == Renderer::Pixel) as usize,
                        set: |c, i| c.appearance.renderer = if i == 1 { Renderer::Pixel } else { Renderer::Cell },
                    },
                ),
                setting(
                    "appearance.style",
                    "Style",
                    "Rise: per-word gradient wipe with glow and springy emphasis. Flow: one soft edge sweeping the line, rippling scroll and flame emphasis.",
                    Kind::Choice {
                        options: &["Rise", "Flow"],
                        get: |c| (c.appearance.style == VisualStyle::Flow) as usize,
                        set: |c, i| c.appearance.style = if i == 1 { VisualStyle::Flow } else { VisualStyle::Rise },
                    },
                ),
                setting(
                    "appearance.albumTheming",
                    "Album art theming",
                    "Colour the lyrics and background from the album cover.",
                    Kind::Toggle {
                        get: |c| c.appearance.album_theming,
                        set: |c, v| c.appearance.album_theming = v,
                    },
                ),
                setting(
                    "appearance.background",
                    "Background",
                    "What to paint behind the lyrics when album art theming is on. None keeps the terminal background.",
                    Kind::Choice {
                        options: &["None", "Solid", "Gradient"],
                        get: |c| match c.appearance.background {
                            Background::None => 0,
                            Background::Solid => 1,
                            Background::Gradient => 2,
                        },
                        set: |c, i| {
                            c.appearance.background = match i {
                                0 => Background::None,
                                1 => Background::Solid,
                                _ => Background::Gradient,
                            }
                        },
                    },
                ),
                setting(
                    "appearance.albumArt",
                    "Cover art",
                    "Show the album cover in the header. Needs a terminal with kitty graphics; otherwise nothing is shown.",
                    Kind::Toggle {
                        get: |c| c.appearance.album_art,
                        set: |c, v| c.appearance.album_art = v,
                    },
                ),
                setting(
                    "appearance.showHeader",
                    "Track header",
                    "Title, artist and album above the lyrics.",
                    Kind::Toggle {
                        get: |c| c.appearance.show_header,
                        set: |c, v| c.appearance.show_header = v,
                    },
                ),
                setting(
                    "appearance.sourceInHeader",
                    "Source in header",
                    "Shows where the lyrics came from in the track header instead of at the end of the lyrics.",
                    Kind::Toggle {
                        get: |c| c.appearance.source_in_header,
                        set: |c, v| c.appearance.source_in_header = v,
                    },
                ),
                setting(
                    "appearance.cleanTitles",
                    "Clean titles",
                    "Hides the featured artists, like \"(feat. …)\", from the song title.",
                    Kind::Toggle {
                        get: |c| c.appearance.clean_titles,
                        set: |c, v| c.appearance.clean_titles = v,
                    },
                ),
                setting(
                    "appearance.showProgress",
                    "Progress bar",
                    "Song position below the lyrics.",
                    Kind::Toggle {
                        get: |c| c.appearance.show_progress,
                        set: |c, v| c.appearance.show_progress = v,
                    },
                ),
                setting(
                    "appearance.showStatus",
                    "Status bar",
                    "Player, offset and key hints at the bottom.",
                    Kind::Toggle {
                        get: |c| c.appearance.show_status,
                        set: |c, v| c.appearance.show_status = v,
                    },
                ),
                setting(
                    "appearance.alignment",
                    "Alignment",
                    "Left keeps duets on opposite sides. Center centres every line.",
                    Kind::Choice {
                        options: &["Left", "Center"],
                        get: |c| (c.appearance.alignment == Alignment::Center) as usize,
                        set: |c, i| c.appearance.alignment = if i == 1 { Alignment::Center } else { Alignment::Left },
                    },
                ),
                setting(
                    "appearance.lineGap",
                    "Line gap",
                    "Blank rows between lyric lines.",
                    Kind::Number {
                        min: 0.0,
                        max: 3.0,
                        step: 1.0,
                        decimals: 0,
                        unit: "",
                        get: |c| c.appearance.line_gap as f64,
                        set: |c, v| c.appearance.line_gap = v as u16,
                    },
                ),
                setting(
                    "appearance.depthDimming",
                    "Depth dimming",
                    "Lines further from the current one get fainter, standing in for blur in the cell renderer.",
                    Kind::Toggle {
                        get: |c| c.appearance.depth_dimming,
                        set: |c, v| c.appearance.depth_dimming = v,
                    },
                ),
                setting(
                    "appearance.fadePrevious",
                    "Fade sung lines",
                    "Lines fade away once sung.",
                    Kind::Toggle {
                        get: |c| c.appearance.fade_previous,
                        set: |c, v| c.appearance.fade_previous = v,
                    },
                ),
                setting(
                    "appearance.glow",
                    "Glow",
                    "Words brighten toward the accent colour as they are sung.",
                    Kind::Toggle {
                        get: |c| c.appearance.glow,
                        set: |c, v| c.appearance.glow = v,
                    },
                ),
                setting(
                    "appearance.emphasis",
                    "Emphasis on held words",
                    "Words held for a second or more animate letter by letter.",
                    Kind::Toggle {
                        get: |c| c.appearance.emphasis,
                        set: |c, v| c.appearance.emphasis = v,
                    },
                ),
                setting(
                    "appearance.syllableSpacing",
                    "Syllable spacing",
                    "Pixel renderer, Rise style. Joined keeps the syllables of a word touching as they grow and shrink. Separate scales each syllable on its own, like Spicy Lyrics, so small gaps open inside words.",
                    Kind::Choice {
                        options: &["Joined", "Separate"],
                        get: |c| (c.appearance.syllable_spacing == SyllableSpacing::Separate) as usize,
                        set: |c, i| {
                            c.appearance.syllable_spacing = if i == 1 { SyllableSpacing::Separate } else { SyllableSpacing::Joined }
                        },
                    },
                ),
                setting(
                    "appearance.flowMergeWords",
                    "Merge split words in Flow",
                    "Flow style. Off sweeps and lifts each syllable of a split word on its own timing. On treats the whole word as one piece.",
                    Kind::Toggle {
                        get: |c| c.appearance.flow_merge_words,
                        set: |c, v| c.appearance.flow_merge_words = v,
                    },
                ),
                setting(
                    "appearance.contrast",
                    "Contrast",
                    "Multiplies how bright unsung and sung lines are.",
                    Kind::Number {
                        min: 0.5,
                        max: 2.5,
                        step: 0.05,
                        decimals: 2,
                        unit: "×",
                        get: |c| c.appearance.contrast as f64,
                        set: |c, v| c.appearance.contrast = v as f32,
                    },
                ),
                setting(
                    "appearance.fps",
                    "Frame rate",
                    "Animation frame rate of the cell renderer.",
                    Kind::Number {
                        min: 15.0,
                        max: 144.0,
                        step: 5.0,
                        decimals: 0,
                        unit: "fps",
                        get: |c| c.appearance.fps as f64,
                        set: |c, v| c.appearance.fps = v as u32,
                    },
                ),
                setting(
                    "appearance.pixelFps",
                    "Pixel frame rate",
                    "Frame rate of the pixel renderer. Each frame is a full image, so keep it modest.",
                    Kind::Number {
                        min: 10.0,
                        max: 60.0,
                        step: 5.0,
                        decimals: 0,
                        unit: "fps",
                        get: |c| c.appearance.pixel_fps as f64,
                        set: |c, v| c.appearance.pixel_fps = v as u32,
                    },
                ),
                setting(
                    "appearance.fontFamily",
                    "Pixel font",
                    "Font family for the pixel renderer. Empty uses the system sans-serif font.",
                    Kind::Text {
                        get: |c| c.appearance.font_family.clone(),
                        set: |c, v| c.appearance.font_family = v.trim().to_string(),
                        secret: false,
                        placeholder: "sans-serif",
                        folder: false,
                    },
                ),
                setting(
                    "appearance.fontWeight",
                    "Pixel font weight",
                    "100 is thin, 400 regular, 700 bold, 900 black.",
                    Kind::Number {
                        min: 100.0,
                        max: 900.0,
                        step: 100.0,
                        decimals: 0,
                        unit: "",
                        get: |c| c.appearance.font_weight as f64,
                        set: |c, v| c.appearance.font_weight = v as u16,
                    },
                ),
                setting(
                    "appearance.fontScale",
                    "Pixel font size",
                    "Lyrics size in the pixel renderer, in terminal rows.",
                    Kind::Number {
                        min: 1.0,
                        max: 6.0,
                        step: 0.1,
                        decimals: 1,
                        unit: "rows",
                        get: |c| c.appearance.font_scale as f64,
                        set: |c, v| c.appearance.font_scale = v as f32,
                    },
                ),
            ],
        },
        Section {
            title: "Scrolling",
            items: vec![
                setting(
                    "scroll.staggered",
                    "Staggered scrolling",
                    "Each line follows the one above it with a short delay, rippling down the screen, or up it when you go back. Flow always ripples in its own way.",
                    Kind::Toggle {
                        get: |c| c.scroll.staggered,
                        set: |c, v| c.scroll.staggered = v,
                    },
                ),
                setting(
                    "scroll.smooth",
                    "Smooth scrolling",
                    "Lyrics glide to the next line and settle softly instead of moving there quickly. Works together with Staggered scrolling. Flow always uses its own motion.",
                    Kind::Toggle {
                        get: |c| c.scroll.smooth,
                        set: |c, v| c.scroll.smooth = v,
                    },
                ),
                setting(
                    "scroll.speed",
                    "Speed",
                    "How fast the lyrics scroll to the next line. Higher is faster.",
                    Kind::Number {
                        min: 0.25,
                        max: 3.0,
                        step: 0.05,
                        decimals: 2,
                        unit: "×",
                        get: |c| c.scroll.speed,
                        set: |c, v| c.scroll.speed = v,
                    },
                ),
                setting(
                    "scroll.leadMs",
                    "Scroll ahead",
                    "Start moving to the next line this long before it is sung, so it is in place when it begins.",
                    Kind::Number {
                        min: 0.0,
                        max: 1500.0,
                        step: 50.0,
                        decimals: 0,
                        unit: "ms",
                        get: |c| c.scroll.lead_ms as f64,
                        set: |c, v| c.scroll.lead_ms = v as u32,
                    },
                ),
                setting(
                    "scroll.holdBackground",
                    "Wait for background vocals",
                    "Keep a line in focus until its background vocals end, even when the next line is already being sung. When off, the lyrics move on as soon as the next line starts.",
                    Kind::Toggle {
                        get: |c| c.scroll.hold_background,
                        set: |c, v| c.scroll.hold_background = v,
                    },
                ),
                setting(
                    "scroll.clickSeek",
                    "Click to seek",
                    "Clicking the lyrics jumps the song there: to the start of the line, or to the clicked word when the sync has word timings. Needs playback controls and mouse input.",
                    Kind::Choice {
                        options: &["Off", "Lines", "Words"],
                        get: |c| match c.scroll.click_seek {
                            ClickSeek::Off => 0,
                            ClickSeek::Lines => 1,
                            ClickSeek::Words => 2,
                        },
                        set: |c, i| {
                            c.scroll.click_seek = match i {
                                0 => ClickSeek::Off,
                                1 => ClickSeek::Lines,
                                _ => ClickSeek::Words,
                            }
                        },
                    },
                ),
                setting(
                    "desktop.hoverHighlight",
                    "Hover highlight",
                    "How the line or word under the pointer shows that a click jumps there. Colored brightens it, Box draws a soft box around it.",
                    Kind::Choice {
                        options: &["Colored", "Box", "Off"],
                        get: |c| match c.desktop.hover_highlight {
                            HoverHighlight::Colored => 0,
                            HoverHighlight::Box => 1,
                            HoverHighlight::Off => 2,
                        },
                        set: |c, i| {
                            c.desktop.hover_highlight = match i {
                                0 => HoverHighlight::Colored,
                                1 => HoverHighlight::Box,
                                _ => HoverHighlight::Off,
                            }
                        },
                    },
                ),
                setting(
                    "lyrics.resumeFollowSecs",
                    "Resume following after",
                    "Seconds after you stop scrolling before the lyrics follow the song again.",
                    Kind::Number {
                        min: 1.0,
                        max: 60.0,
                        step: 1.0,
                        decimals: 0,
                        unit: "s",
                        get: |c| c.lyrics.resume_follow_secs,
                        set: |c, v| c.lyrics.resume_follow_secs = v,
                    },
                ),
                setting(
                    "appearance.mouse",
                    "Mouse",
                    "Mouse wheel scrolling and clicking on the lyrics and progress bar. Turn off to keep the terminal's own text selection.",
                    Kind::Toggle {
                        get: |c| c.appearance.mouse,
                        set: |c, v| c.appearance.mouse = v,
                    },
                ),
            ],
        },
        Section {
            title: "Lyrics",
            items: vec![
                setting(
                    "providers.preferSynced",
                    "Prefer synced lyrics",
                    "Ask the providers for the best sync: word sync beats line sync, which beats unsynced lyrics. When several have the same kind, the priority order decides. Off: use the first provider that has any lyrics.",
                    Kind::Toggle {
                        get: |c| c.providers.prefer_synced,
                        set: |c, v| c.providers.prefer_synced = v,
                    },
                ),
                setting(
                    "lyrics.romanization",
                    "Romanization",
                    "Show a romanized line under lyrics that have one.",
                    Kind::Toggle {
                        get: |c| c.lyrics.romanization,
                        set: |c, v| c.lyrics.romanization = v,
                    },
                ),
                setting(
                    "lyrics.translation",
                    "Translation",
                    "Show a translated line under lyrics that have one.",
                    Kind::Toggle {
                        get: |c| c.lyrics.translation,
                        set: |c, v| c.lyrics.translation = v,
                    },
                ),
                setting(
                    "lyrics.backgroundVocals",
                    "Background vocals",
                    "Show background vocal lines.",
                    Kind::Toggle {
                        get: |c| c.lyrics.background_vocals,
                        set: |c, v| c.lyrics.background_vocals = v,
                    },
                ),
                setting(
                    "lyrics.fixBackgroundLines",
                    "Fix background lines",
                    "On word-synced lyrics without background vocals, move words in parentheses into a background line.",
                    Kind::Toggle {
                        get: |c| c.lyrics.fix_background_lines,
                        set: |c, v| c.lyrics.fix_background_lines = v,
                    },
                ),
                setting(
                    "lyrics.interludes",
                    "Interlude dots",
                    "Show animated dots during instrumental breaks.",
                    Kind::Toggle {
                        get: |c| c.lyrics.interludes,
                        set: |c, v| c.lyrics.interludes = v,
                    },
                ),
                setting(
                    "lyrics.interludeThresholdSecs",
                    "Interlude threshold",
                    "The shortest gap between lines that counts as an instrumental break.",
                    Kind::Number {
                        min: 1.0,
                        max: 15.0,
                        step: 0.5,
                        decimals: 1,
                        unit: "s",
                        get: |c| c.lyrics.interlude_threshold_secs,
                        set: |c, v| c.lyrics.interlude_threshold_secs = v,
                    },
                ),
                setting(
                    "lyrics.reserveInterludeSpace",
                    "Reserve interlude space",
                    "Keep an empty line for the interlude dots at all times instead of pushing the lines below away when they appear.",
                    Kind::Toggle {
                        get: |c| c.lyrics.reserve_interlude_space,
                        set: |c, v| c.lyrics.reserve_interlude_space = v,
                    },
                ),
                setting(
                    "lyrics.interludesOverBackground",
                    "Interludes over background vocals",
                    "Show the interlude dots even while background vocals are being sung. Off waits for the background vocals to finish.",
                    Kind::Toggle {
                        get: |c| c.lyrics.interludes_over_background,
                        set: |c, v| c.lyrics.interludes_over_background = v,
                    },
                ),
                setting(
                    "lyrics.joinSplitWords",
                    "Join split words",
                    "Merge syllables of one word into a single unit for a smoother wipe.",
                    Kind::Toggle {
                        get: |c| c.lyrics.join_split_words,
                        set: |c, v| c.lyrics.join_split_words = v,
                    },
                ),
            ],
        },
        Section {
            title: "Sync",
            items: vec![
                setting(
                    "sync.offsetMs",
                    "Global offset",
                    "Shifts every song's lyrics. Positive shows lines earlier. Per-track offsets ([ and ]) add to this.",
                    Kind::Number {
                        min: -3000.0,
                        max: 3000.0,
                        step: 10.0,
                        decimals: 0,
                        unit: "ms",
                        get: |c| c.sync.offset_ms as f64,
                        set: |c, v| c.sync.offset_ms = v as i64,
                    },
                ),
                setting(
                    "sync.smoothing",
                    "Smoothing",
                    "Glide small position corrections from the player instead of jumping.",
                    Kind::Toggle {
                        get: |c| c.sync.smoothing,
                        set: |c, v| c.sync.smoothing = v,
                    },
                ),
                setting(
                    "sync.snapThresholdMs",
                    "Snap threshold",
                    "Corrections larger than this jump immediately, such as after a seek.",
                    Kind::Number {
                        min: 100.0,
                        max: 3000.0,
                        step: 50.0,
                        decimals: 0,
                        unit: "ms",
                        get: |c| c.sync.snap_threshold_ms as f64,
                        set: |c, v| c.sync.snap_threshold_ms = v as u64,
                    },
                ),
            ],
        },
        Section {
            title: "Controls",
            items: vec![
                setting(
                    "controls.enabled",
                    "Playback controls",
                    "Let Rhylo play, pause, seek and skip through the system media interface. Off keeps it read-only.",
                    Kind::Toggle {
                        get: |c| c.controls.enabled,
                        set: |c, v| c.controls.enabled = v,
                    },
                ),
                setting(
                    "controls.seekStepSecs",
                    "Seek step",
                    "How far h / l and the arrow keys seek.",
                    Kind::Number {
                        min: 1.0,
                        max: 60.0,
                        step: 1.0,
                        decimals: 0,
                        unit: "s",
                        get: |c| c.controls.seek_step_secs as f64,
                        set: |c, v| c.controls.seek_step_secs = v as u32,
                    },
                ),
                setting(
                    "controls.rememberSettings",
                    "Remember settings position",
                    "Reopening settings soon after closing them lands on the same tab and setting you left. Off always starts at the top.",
                    Kind::Toggle {
                        get: |c| c.controls.remember_settings,
                        set: |c, v| c.controls.remember_settings = v,
                    },
                ),
                setting(
                    "controls.rememberSettingsSecs",
                    "Remember position for",
                    "How long after closing settings they reopen where you left them.",
                    Kind::Number {
                        min: 5.0,
                        max: 600.0,
                        step: 5.0,
                        decimals: 0,
                        unit: "s",
                        get: |c| c.controls.remember_settings_secs as f64,
                        set: |c, v| c.controls.remember_settings_secs = v as u32,
                    },
                ),
            ],
        },
        Section {
            title: "Cache",
            items: vec![
                setting(
                    "cache.enabled",
                    "Cache lyrics",
                    "Keep fetched lyrics on disk so repeat plays need no requests.",
                    Kind::Toggle {
                        get: |c| c.cache.enabled,
                        set: |c, v| c.cache.enabled = v,
                    },
                ),
                setting(
                    "cache.ttlDays",
                    "Keep cached lyrics for",
                    "Cached lyrics are refetched after this. Spicy Lyrics' terms cap storage at 30 days.",
                    Kind::Number {
                        min: 1.0,
                        max: MAX_TTL_DAYS as f64,
                        step: 1.0,
                        decimals: 0,
                        unit: "days",
                        get: |c| c.cache.ttl_days as f64,
                        set: |c, v| c.cache.ttl_days = v as u32,
                    },
                ),
                item("Clear cache", "Delete every cached lyric and lookup.", Kind::Action(SettingsAction::ClearCache)),
                setting(
                    "desktop.animatedCovers.cache",
                    "Cover caching",
                    "Save to disk streams a cover the first time it plays and keeps a copy, so it loops and replays from disk. Always stream fetches it from Apple every time and writes nothing.",
                    Kind::Choice {
                        options: &["Save to disk", "Always stream"],
                        get: |c| (c.desktop.animated_covers.cache == CoverCache::Stream) as usize,
                        set: |c, i| c.desktop.animated_covers.cache = if i == 1 { CoverCache::Stream } else { CoverCache::Disk },
                    },
                ),
                setting(
                    "desktop.animatedCovers.cacheLimitMb",
                    "Cover cache size",
                    "How much disk space saved covers may take. The ones played longest ago are removed first.",
                    Kind::Choice {
                        options: &["256 MB", "512 MB", "1 GB", "2 GB", "5 GB", "Unlimited"],
                        get: |c| COVER_CACHE_LIMITS_MB.iter().position(|m| *m == c.desktop.animated_covers.cache_limit_mb).unwrap_or(2),
                        set: |c, i| c.desktop.animated_covers.cache_limit_mb = COVER_CACHE_LIMITS_MB[i.min(5)],
                    },
                ),
                setting(
                    "desktop.animatedCovers.lookupDays",
                    "Remember missing covers for",
                    "How long Rhylo remembers that an album has no animated cover before asking Apple again.",
                    Kind::Choice {
                        options: &["1 day", "7 days", "30 days", "Forever"],
                        get: |c| COVER_LOOKUP_DAYS.iter().position(|d| *d == c.desktop.animated_covers.lookup_days).unwrap_or(2),
                        set: |c, i| c.desktop.animated_covers.lookup_days = COVER_LOOKUP_DAYS[i.min(3)],
                    },
                ),
                item(CLEAR_COVERS_LABEL, "Delete every saved animated cover and lookup.", Kind::Action(SettingsAction::ClearCovers)),
            ],
        },
        Section {
            title: UPDATES_SECTION,
            items: vec![
                item(UPDATE_LABEL, "", Kind::Action(SettingsAction::Update)),
                setting(
                    "updates.check",
                    "Check for updates",
                    "Look for a new release on GitHub when Rhylo starts and every 12 hours while it runs. Nothing is downloaded unless you install it or turn on automatic installs.",
                    Kind::Toggle {
                        get: |c| c.updates.check,
                        set: |c, v| c.updates.check = v,
                    },
                ),
                setting(
                    "updates.autoInstall",
                    "Install updates automatically",
                    "Download and install a new release as soon as it is found. It takes over the next time Rhylo starts, or right away if you restart from here.",
                    Kind::Toggle {
                        get: |c| c.updates.auto_install,
                        set: |c, v| c.updates.auto_install = v,
                    },
                ),
            ],
        },
        Section {
            title: "About",
            items: vec![
                item(
                    &format!("Rhylo v{}", env!("CARGO_PKG_VERSION")),
                    "Synced lyrics for whatever is playing, in a window (rhylo) or in the terminal (rhylo tui).",
                    Kind::Info,
                ),
                item(
                    "Unofficial",
                    "Rhylo is an unofficial app. It is not made, endorsed or supported by Spicy Lyrics, lrc.red, Better Lyrics (Unison), lrcmux or LRCLIB; it uses their public APIs.",
                    Kind::Info,
                ),
                item(
                    "Credits",
                    "Lyrics are credited to the provider that served them, in the track header or at the end of the lyrics, and community syncs to the people who made them.",
                    Kind::Info,
                ),
                item("Config file", &crate::config::Config::path().display().to_string(), Kind::Info),
                setting(
                    "general.liveReload",
                    "Live reload config",
                    "Apply changes to the config file as soon as it is saved, for example from an editor. Off: edits are only read when Rhylo starts or a rhylo settings command tells it to reload.",
                    Kind::Toggle {
                        get: |c| c.general.live_reload,
                        set: |c, v| c.general.live_reload = v,
                    },
                ),
                setting(
                    "logs.level",
                    "Log level",
                    "How much Rhylo writes to its log. Info covers starting up, players, songs, lyrics and every problem. Debug and Trace add details that help with tracking down a bug.",
                    Kind::Choice {
                        options: &["Off", "Errors only", "Warnings", "Info", "Debug", "Trace"],
                        get: |c| LogLevel::ALL.iter().position(|l| *l == c.logs.level).unwrap_or(3),
                        set: |c, i| c.logs.level = LogLevel::ALL[i.min(5)],
                    },
                ),
                setting(
                    "logs.keepDays",
                    "Keep logs for",
                    "Every launch writes a log of its own. Older ones are deleted when Rhylo starts.",
                    Kind::Choice {
                        options: &["1 day", "3 days", "1 week", "2 weeks", "1 month", "3 months", "Forever"],
                        get: |c| if c.logs.keep_days == 0 { 6 } else { nearest(&KEEP_LOG_DAYS[..6], c.logs.keep_days) },
                        set: |c, i| c.logs.keep_days = KEEP_LOG_DAYS[i.min(6)],
                    },
                ),
                item(
                    "Current log",
                    "Copy everything Rhylo logged since it started, for example to paste into a bug report. API keys are left out; song titles and player names are not.",
                    Kind::Action(SettingsAction::CopyLog),
                ),
                item(
                    "Previous log",
                    "Copy the log of the launch before this one, for example after Rhylo crashed.",
                    Kind::Action(SettingsAction::CopyPreviousLog),
                ),
                item(
                    "Clear logs",
                    "Delete the logs of earlier launches. The current log and those of other running Rhylo windows and widgets stay.",
                    Kind::Action(SettingsAction::ClearLogs),
                ),
                item(
                    "Welcome tour",
                    "Walk through setting up the player and providers again, then try the main looks on a song that is playing.",
                    Kind::Action(SettingsAction::Onboarding),
                ),
                item(
                    "Reset all settings",
                    "Restore every setting to its default, including API keys.",
                    Kind::Action(SettingsAction::ResetDefaults),
                ),
            ],
        },
    ]
}

pub fn keyed_items() -> Vec<(String, Item)> {
    let cfg = Config::default();
    let mut out = Vec::new();
    for s in all_sections(&cfg, true).into_iter().chain(desktop_sections()) {
        out.extend(s.items.into_iter().filter(|i| !i.key.is_empty()).map(|i| (s.title.to_string(), i)));
    }
    if ndi_settings::SUPPORTED {
        out.extend(ndi_settings::items().into_iter().map(|i| (ndi_settings::SECTION.to_string(), i)));
    }
    for p in crate::providers::KNOWN_PROVIDERS {
        out.extend(provider_page(p.id).into_iter().filter(|i| !i.key.is_empty()).map(|i| (p.name.to_string(), i)));
    }
    out
}

pub fn value_text(cfg: &Config, kind: &Kind) -> String {
    match kind {
        Kind::Toggle { get, .. } => if get(cfg) { "On" } else { "Off" }.into(),
        Kind::Choice { options, get, .. } => options.get(get(cfg)).copied().unwrap_or("?").into(),
        Kind::Number {
            get, decimals, unit, ..
        } => {
            let v = get(cfg);
            let n = format!("{v:.decimals$}", decimals = *decimals);
            if unit.is_empty() { n } else { format!("{n} {unit}") }
        }
        Kind::Text {
            get,
            secret,
            placeholder,
            ..
        } => {
            let v = get(cfg);
            if *secret && cfg.providers.spicy_lyrics.key_from_env() {
                "Set by environment".into()
            } else if v.is_empty() {
                format!("({placeholder})")
            } else if *secret {
                let tail: String = v.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
                format!("••••••{tail}")
            } else {
                v
            }
        }
        Kind::Provider(id) => {
            let pos = ordered_ids(cfg).iter().position(|p| p == id).map(|p| p + 1).unwrap_or(0);
            let on = cfg.providers.is_enabled(id);
            format!("#{pos} {}", if on { "On" } else { "Off" })
        }
        Kind::Preset { pixel } => Preset::detect(cfg, *pixel).map(|p| p.label()).unwrap_or("Custom").into(),
        Kind::Action(_) => "↵".into(),
        Kind::Info => String::new(),
    }
}

pub fn find_item(cfg: &Config, pixel: bool, section: &str, label: &str) -> Option<Item> {
    sections(cfg, pixel)
        .into_iter()
        .find(|s| s.title == section)?
        .items
        .into_iter()
        .find(|i| i.label == label)
}

pub fn adjustable(kind: &Kind) -> bool {
    matches!(kind, Kind::Toggle { .. } | Kind::Choice { .. } | Kind::Number { .. } | Kind::Preset { .. })
}

pub fn step_value(cfg: &mut Config, kind: &Kind, dir: i32, shift: bool) -> bool {
    match kind {
        Kind::Choice { options, get, set } => {
            let n = options.len() as i32;
            set(cfg, ((get(cfg) as i32 + dir).rem_euclid(n)) as usize);
            true
        }
        Kind::Number {
            min, max, step, get, set, ..
        } => {
            let mult = if shift { 10.0 } else { 1.0 };
            let v = (get(cfg) + dir as f64 * step * mult).clamp(*min, *max);
            set(cfg, (v / step).round() * step);
            true
        }
        Kind::Toggle { get, set } => {
            set(cfg, !get(cfg));
            true
        }
        Kind::Preset { pixel } => {
            let n = Preset::ALL.len() as i32;
            let next = match Preset::detect(cfg, *pixel).and_then(|p| Preset::ALL.iter().position(|q| *q == p)) {
                Some(i) => (i as i32 + dir).rem_euclid(n),
                None if dir > 0 => 0,
                None => n - 1,
            };
            Preset::ALL[next as usize].apply(cfg);
            true
        }
        _ => false,
    }
}

#[derive(Clone)]
pub struct SettingsState {
    pub section: usize,
    pub item: usize,
    pub page: Option<String>,
    pub editing: Option<TextEdit>,
    pub confirm: Option<SettingsAction>,
    pub search: Search,
    pub pixel: bool,
}

impl SettingsState {
    pub fn new(pixel: bool) -> Self {
        Self {
            section: 0,
            item: 0,
            page: None,
            editing: None,
            confirm: None,
            search: Search::default(),
            pixel,
        }
    }

    pub fn reopen(left: Option<(SettingsState, Instant)>, cfg: &Config, pixel: bool, now: Instant) -> Self {
        let window = Duration::from_secs(cfg.controls.remember_settings_secs as u64);
        match left {
            Some((state, at)) if cfg.controls.remember_settings && now.saturating_duration_since(at) <= window => Self {
                editing: None,
                confirm: None,
                search: Search::default(),
                pixel,
                ..state
            },
            _ => Self::new(pixel),
        }
    }

    pub fn sections(&self, cfg: &Config) -> Vec<Section> {
        sections(cfg, self.pixel)
    }

    pub fn resettle(&mut self, before: &[Section], after: &[Section]) {
        let Some(old) = before.get(self.section) else { return };
        let place = |title: &str| after.iter().position(|s| s.title == title);
        match place(old.title) {
            Some(i) => {
                self.section = i;
                let item = old.items.get(self.item).filter(|i| self.page.is_none() && !i.key.is_empty());
                if let Some(at) = item.and_then(|o| after[i].items.iter().position(|n| n.key == o.key)) {
                    self.item = at;
                }
            }
            None => {
                self.section = place(ndi_settings::AFTER).unwrap_or(0);
                self.item = after[self.section].items.iter().position(|i| i.label == ndi_settings::SWITCH_LABEL).unwrap_or(0);
                self.page = None;
                self.editing = None;
                self.confirm = None;
            }
        }
        self.search.opened = None;
    }

    pub fn items(&self, cfg: &Config) -> Vec<Item> {
        match &self.page {
            Some(id) => provider_page(id),
            None => {
                let mut secs = self.sections(cfg);
                let i = self.section.min(secs.len() - 1);
                secs.swap_remove(i).items
            }
        }
    }
}

pub enum SettingsOutcome {
    None,
    Close,
    Changed,
    Action(SettingsAction),
    Locked(String),
    Copy(String),
}

pub fn lock_message(o: &crate::overrides::Override) -> String {
    format!("Locked: set by {} for this session", o.flag)
}

fn locked(o: Option<&crate::overrides::Override>) -> Option<SettingsOutcome> {
    o.map(|o| SettingsOutcome::Locked(lock_message(o)))
}

fn move_provider(cfg: &mut Config, id: &str, delta: i32) {
    let mut ids = ordered_ids(cfg);
    let Some(pos) = ids.iter().position(|p| p == id) else { return };
    let new = (pos as i32 + delta).clamp(0, ids.len() as i32 - 1) as usize;
    if new != pos {
        let p = ids.remove(pos);
        ids.insert(new, p);
        cfg.providers.order = ids;
    }
}

fn reset_item(state: &mut SettingsState, cfg: &mut Config, kind: &Kind) -> bool {
    let d = Config::default();
    match kind {
        Kind::Toggle { get, set } => {
            let v = get(&d);
            let changed = get(cfg) != v;
            set(cfg, v);
            changed
        }
        Kind::Choice { get, set, .. } => {
            let v = get(&d);
            let changed = get(cfg) != v;
            set(cfg, v);
            changed
        }
        Kind::Number { get, set, .. } => {
            let v = get(&d);
            let changed = get(cfg) != v;
            set(cfg, v);
            changed
        }
        Kind::Text { get, set, .. } => {
            let v = get(&d);
            let changed = get(cfg) != v;
            set(cfg, v);
            changed
        }
        Kind::Provider(id) => {
            let before = (ordered_ids(cfg), cfg.providers.is_enabled(id));
            cfg.providers.set_enabled(id, d.providers.is_enabled(id));
            let want = ordered_ids(&d).iter().position(|p| p == id);
            let have = ordered_ids(cfg).iter().position(|p| p == id);
            if let (Some(want), Some(have)) = (want, have) {
                move_provider(cfg, id, want as i32 - have as i32);
                state.item = ordered_ids(cfg).iter().position(|p| p == id).unwrap_or(state.item);
            }
            before != (ordered_ids(cfg), cfg.providers.is_enabled(id))
        }
        Kind::Preset { .. } | Kind::Action(_) | Kind::Info => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Direct {
    Choose(usize),
    Fraction(f64),
}

pub fn set_direct(state: &mut SettingsState, cfg: &mut Config, row: usize, value: Direct) -> SettingsOutcome {
    let items = state.items(cfg);
    let Some(current) = items.get(row) else { return SettingsOutcome::None };
    state.item = row;
    state.editing = None;
    state.confirm = None;
    state.search.focused = false;
    direct_item(cfg, current, value)
}

pub fn direct_item(cfg: &mut Config, item: &Item, value: Direct) -> SettingsOutcome {
    if let Some(out) = locked(crate::overrides::item_lock(item)) {
        return out;
    }
    match (&item.kind, value) {
        (Kind::Choice { options, get, set }, Direct::Choose(i)) if i < options.len() => {
            if get(cfg) == i {
                return SettingsOutcome::None;
            }
            set(cfg, i);
        }
        (Kind::Toggle { get, set }, Direct::Choose(i)) => {
            if get(cfg) == (i == 1) {
                return SettingsOutcome::None;
            }
            set(cfg, i == 1);
        }
        (Kind::Number { min, max, step, get, set, .. }, Direct::Fraction(f)) => {
            let raw = min + (max - min) * f.clamp(0.0, 1.0);
            let v = (min + ((raw - min) / step).round() * step).clamp(*min, *max);
            if (get(cfg) - v).abs() < step / 2.0 {
                return SettingsOutcome::None;
            }
            set(cfg, v);
        }
        _ => return SettingsOutcome::None,
    }
    SettingsOutcome::Changed
}

pub fn leave_page(state: &mut SettingsState, cfg: &Config) {
    if let Some(id) = state.page.take() {
        state.item = ordered_ids(cfg).iter().position(|p| *p == id).unwrap_or(0);
    }
}

pub fn handle_key(state: &mut SettingsState, cfg: &mut Config, key: KeyEvent) -> SettingsOutcome {
    if let Some(out) = settings_search::handle_key(state, cfg, key) {
        return out;
    }
    let secs = state.sections(cfg);
    state.section = state.section.min(secs.len() - 1);
    let items = state.items(cfg);
    state.item = state.item.min(items.len().saturating_sub(1));
    let current = &items[state.item];

    if let Some(buf) = state.editing.as_mut() {
        match key.code {
            KeyCode::Esc => state.editing = None,
            KeyCode::Enter => {
                let value = buf.text().to_string();
                state.editing = None;
                if let Kind::Text { set, .. } = &current.kind {
                    set(cfg, value);
                    return SettingsOutcome::Changed;
                }
            }
            KeyCode::Tab if matches!(current.kind, Kind::Text { folder: true, .. }) => {
                if let Some(done) = crate::ui::library::complete_path(buf.text(), true) {
                    buf.set(done);
                }
            }
            _ => {
                if let Edit::Copy(s) = buf.key(key) {
                    return SettingsOutcome::Copy(s);
                }
            }
        }
        return SettingsOutcome::None;
    }

    if let Some(action) = state.confirm {
        state.confirm = None;
        if matches!(key.code, KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter) {
            return SettingsOutcome::Action(action);
        }
        return SettingsOutcome::None;
    }

    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let value_lock = match &current.kind {
        Kind::Provider(_) => None,
        _ => crate::overrides::item_lock(current),
    };
    match key.code {
        KeyCode::Esc if state.page.is_some() => leave_page(state, cfg),
        KeyCode::Esc | KeyCode::Char('q') => return SettingsOutcome::Close,
        KeyCode::Tab => {
            state.page = None;
            state.section = (state.section + 1) % secs.len();
            state.item = 0;
        }
        KeyCode::BackTab => {
            state.page = None;
            state.section = (state.section + secs.len() - 1) % secs.len();
            state.item = 0;
        }
        KeyCode::Right | KeyCode::Char('l') if matches!(current.kind, Kind::Provider(_)) => {
            if let Kind::Provider(id) = &current.kind {
                state.page = Some(id.clone());
                state.item = 0;
            }
        }
        KeyCode::Left | KeyCode::Char('h')
            if state.page.is_some()
                && !matches!(current.kind, Kind::Choice { .. } | Kind::Number { .. } | Kind::Toggle { .. }) =>
        {
            leave_page(state, cfg)
        }
        KeyCode::Up | KeyCode::Down | KeyCode::Char('K') | KeyCode::Char('J')
            if (shift || matches!(key.code, KeyCode::Char('K') | KeyCode::Char('J')))
                && matches!(current.kind, Kind::Provider(_)) =>
        {
            if let Some(out) = locked(crate::overrides::order_lock()) {
                return out;
            }
            if let Kind::Provider(id) = &current.kind {
                let delta = if matches!(key.code, KeyCode::Up | KeyCode::Char('K')) { -1 } else { 1 };
                let id = id.clone();
                move_provider(cfg, &id, delta);
                let new_pos = ordered_ids(cfg).iter().position(|p| *p == id).unwrap_or(state.item);
                state.item = new_pos;
                return SettingsOutcome::Changed;
            }
        }
        KeyCode::Down | KeyCode::Char('j') => state.item = (state.item + 1).min(items.len() - 1),
        KeyCode::Up | KeyCode::Char('k') => state.item = state.item.saturating_sub(1),
        KeyCode::Home | KeyCode::Char('g') => state.item = 0,
        KeyCode::End | KeyCode::Char('G') => state.item = items.len() - 1,
        KeyCode::Left | KeyCode::Char('h') | KeyCode::Right | KeyCode::Char('l') => {
            let dir: i32 = if matches!(key.code, KeyCode::Left | KeyCode::Char('h')) { -1 } else { 1 };
            if adjustable(&current.kind)
                && let Some(out) = locked(value_lock)
            {
                return out;
            }
            if step_value(cfg, &current.kind, dir, shift) {
                return SettingsOutcome::Changed;
            }
            if dir < 0 {
                state.section = (state.section + secs.len() - 1) % secs.len();
            } else {
                state.section = (state.section + 1) % secs.len();
            }
            state.item = 0;
        }
        KeyCode::Enter | KeyCode::Char(' ') if value_lock.is_some() && (adjustable(&current.kind) || matches!(current.kind, Kind::Text { .. })) => {
            return locked(value_lock).unwrap_or(SettingsOutcome::None);
        }
        KeyCode::Char(' ') if matches!(&current.kind, Kind::Provider(id) if crate::overrides::enabled_lock(id).is_some()) => {
            if let Kind::Provider(id) = &current.kind {
                return locked(crate::overrides::enabled_lock(id)).unwrap_or(SettingsOutcome::None);
            }
        }
        KeyCode::Char('r') | KeyCode::Delete | KeyCode::Backspace if crate::overrides::item_lock(current).is_some() => {
            return locked(crate::overrides::item_lock(current)).unwrap_or(SettingsOutcome::None);
        }
        KeyCode::Enter | KeyCode::Char(' ') => match &current.kind {
            Kind::Toggle { .. } | Kind::Choice { .. } | Kind::Preset { .. } => {
                step_value(cfg, &current.kind, 1, false);
                return SettingsOutcome::Changed;
            }
            Kind::Text { get, secret, .. } => {
                state.editing = Some(TextEdit::new(if *secret { String::new() } else { get(cfg) }));
            }
            Kind::Provider(id) => {
                if key.code == KeyCode::Enter {
                    state.page = Some(id.clone());
                    state.item = 0;
                } else {
                    let on = cfg.providers.is_enabled(id);
                    cfg.providers.set_enabled(id, !on);
                    return SettingsOutcome::Changed;
                }
            }
            Kind::Action(a) => match a {
                SettingsAction::PickPlayer | SettingsAction::Onboarding | SettingsAction::Update | SettingsAction::CopyLog | SettingsAction::CopyPreviousLog => return SettingsOutcome::Action(*a),
                _ => state.confirm = Some(*a),
            },
            Kind::Number { .. } | Kind::Info => {}
        },
        KeyCode::Char('r') => {
            if reset_item(state, cfg, &current.kind) {
                return SettingsOutcome::Changed;
            }
        }
        KeyCode::Delete | KeyCode::Backspace => {
            if let Kind::Text { set, .. } = &current.kind {
                set(cfg, String::new());
                return SettingsOutcome::Changed;
            }
        }
        _ => {}
    }
    SettingsOutcome::None
}

pub fn paste(state: &mut SettingsState, text: &str) {
    if state.search.focused {
        state.search.paste(text);
    } else if let Some(buf) = state.editing.as_mut() {
        buf.paste(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventKind;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent {
            code,
            modifiers,
            kind: KeyEventKind::Press,
            state: crossterm::event::KeyEventState::NONE,
        }
    }

    #[test]
    fn reorders_providers() {
        let mut cfg = Config::default();
        let mut st = SettingsState::new(true);
        st.item = 5;
        handle_key(&mut st, &mut cfg, key(KeyCode::Char('K'), KeyModifiers::SHIFT));
        assert_eq!(
            ordered_ids(&cfg),
            vec!["local-library", "spicy-lyrics", "lrc-red", "unison", "lrclib", "lrcmux"]
        );
        assert_eq!(st.item, 4);
        handle_key(&mut st, &mut cfg, key(KeyCode::Char(' '), KeyModifiers::NONE));
        assert!(!cfg.providers.is_enabled("lrclib"));
    }

    #[test]
    fn providers_tab_lists_only_providers() {
        let cfg = Config::default();
        let items = &sections(&cfg, true)[0].items;
        assert_eq!(items.len(), 6);
        assert!(items.iter().all(|i| matches!(i.kind, Kind::Provider(_))));
        assert!(matches!(&items[0].kind, Kind::Provider(id) if id == crate::providers::local::ID));
    }

    #[test]
    fn adds_new_providers_at_their_default_position() {
        let mut cfg = Config::default();
        cfg.providers.order = vec!["lrclib".into(), "spicy-lyrics".into(), "lrc-red".into()];
        assert_eq!(
            ordered_ids(&cfg),
            vec!["local-library", "lrclib", "spicy-lyrics", "unison", "lrcmux", "lrc-red"]
        );
        cfg.providers.order = vec!["local-library".into(), "spicy-lyrics".into(), "lrc-red".into(), "lrclib".into()];
        assert_eq!(
            ordered_ids(&cfg),
            vec!["local-library", "spicy-lyrics", "lrc-red", "unison", "lrcmux", "lrclib"]
        );
        cfg.providers.order = vec![
            "local-library".into(),
            "spicy-lyrics".into(),
            "lrc-red".into(),
            "unison".into(),
            "lrclib".into(),
        ];
        assert_eq!(
            ordered_ids(&cfg),
            vec!["local-library", "spicy-lyrics", "lrc-red", "unison", "lrcmux", "lrclib"]
        );
    }

    #[test]
    fn sets_the_default_library_folder_with_completion() {
        let dir = std::env::temp_dir().join(format!("rhylo-syncdir-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("my-syncs")).unwrap();
        std::fs::write(dir.join("my-song.lrc"), "").unwrap();
        let mut cfg = Config::default();
        let mut st = SettingsState::new(true);
        handle_key(&mut st, &mut cfg, key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(st.page.as_deref(), Some(crate::providers::local::ID));
        st.item = st.items(&cfg).iter().position(|i| i.label == DEFAULT_LIBRARY_LABEL).unwrap();
        handle_key(&mut st, &mut cfg, key(KeyCode::Enter, KeyModifiers::NONE));
        paste(&mut st, &format!("{}/my", dir.display()));
        handle_key(&mut st, &mut cfg, key(KeyCode::Tab, KeyModifiers::NONE));
        let out = handle_key(&mut st, &mut cfg, key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(out, SettingsOutcome::Changed));
        let want = format!("{}/my-syncs", dir.display());
        assert_eq!(cfg.providers.local_library.default_dir, want);
        assert_eq!(cfg.providers.local_library.import_start(), Some(format!("{want}/")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn edits_secret_text_in_provider_page() {
        let mut cfg = Config::default();
        let mut st = SettingsState::new(true);
        st.item = 1;
        handle_key(&mut st, &mut cfg, key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(st.page.as_deref(), Some("spicy-lyrics"));
        assert!(!cfg.providers.spicy_lyrics.use_own_key);
        st.item = 2;
        handle_key(&mut st, &mut cfg, key(KeyCode::Enter, KeyModifiers::NONE));
        paste(&mut st, "sl_sk_abcd1234\n");
        let out = handle_key(&mut st, &mut cfg, key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(out, SettingsOutcome::Changed));
        assert_eq!(cfg.providers.spicy_lyrics.api_key, "sl_sk_abcd1234");
        assert!(cfg.providers.spicy_lyrics.use_own_key);
        let shown = value_text(&cfg, &provider_page("spicy-lyrics")[2].kind);
        assert!(shown.ends_with("1234") && !shown.contains("abcd"));
        handle_key(&mut st, &mut cfg, key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(st.page.is_none());
        assert_eq!(st.item, 1);
    }

    #[test]
    fn provider_pages_have_their_own_tolerance() {
        let mut cfg = Config::default();
        let mut st = SettingsState::new(true);
        st.item = 2;
        handle_key(&mut st, &mut cfg, key(KeyCode::Char('l'), KeyModifiers::NONE));
        assert_eq!(st.page.as_deref(), Some("lrc-red"));
        st.item = 1;
        handle_key(&mut st, &mut cfg, key(KeyCode::Right, KeyModifiers::NONE));
        assert_eq!(cfg.providers.lrc_red.duration_tolerance_secs, 2.5);
        assert_eq!(cfg.providers.lrclib.duration_tolerance_secs, 2.0);
    }

    #[test]
    fn resets_selected_setting() {
        let mut cfg = Config::default();
        let mut st = SettingsState::new(true);
        st.section = sections(&cfg, true).iter().position(|s| s.title == "Sync").unwrap();
        cfg.sync.offset_ms = 420;
        cfg.sync.smoothing = !Config::default().sync.smoothing;
        let out = handle_key(&mut st, &mut cfg, key(KeyCode::Char('r'), KeyModifiers::NONE));
        assert!(matches!(out, SettingsOutcome::Changed));
        assert_eq!(cfg.sync.offset_ms, Config::default().sync.offset_ms);
        assert_ne!(cfg.sync.smoothing, Config::default().sync.smoothing);
        let out = handle_key(&mut st, &mut cfg, key(KeyCode::Char('r'), KeyModifiers::NONE));
        assert!(matches!(out, SettingsOutcome::None));
    }

    #[test]
    fn resets_provider_priority_and_state() {
        let mut cfg = Config::default();
        let mut st = SettingsState::new(true);
        st.item = 3;
        handle_key(&mut st, &mut cfg, key(KeyCode::Char('K'), KeyModifiers::SHIFT));
        handle_key(&mut st, &mut cfg, key(KeyCode::Char(' '), KeyModifiers::NONE));
        let out = handle_key(&mut st, &mut cfg, key(KeyCode::Char('r'), KeyModifiers::NONE));
        assert!(matches!(out, SettingsOutcome::Changed));
        assert_eq!(ordered_ids(&cfg), ordered_ids(&Config::default()));
        assert!(cfg.providers.is_enabled("lrclib"));
        assert_eq!(st.item, 3);
    }

    #[test]
    fn applies_presets_from_appearance() {
        let mut cfg = Config::default();
        let mut st = SettingsState::new(true);
        st.section = sections(&cfg, true).iter().position(|s| s.title == "Appearance").unwrap();
        assert_eq!(value_text(&cfg, &st.items(&cfg)[0].kind), "Rhylo");
        let out = handle_key(&mut st, &mut cfg, key(KeyCode::Left, KeyModifiers::NONE));
        assert!(matches!(out, SettingsOutcome::Changed));
        assert_eq!(Preset::detect(&cfg, true), Some(Preset::SpicyLyrics));
        cfg.appearance.glow = false;
        assert_eq!(value_text(&cfg, &st.items(&cfg)[0].kind), "Custom");
        handle_key(&mut st, &mut cfg, key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(Preset::detect(&cfg, true), Some(Preset::SpicyLyrics));
    }

    #[test]
    fn hides_pixel_settings_without_kitty_graphics() {
        let cfg = Config::default();
        let labels = |pixel: bool| -> Vec<String> {
            sections(&cfg, pixel).into_iter().flat_map(|s| s.items).map(|i| i.label).collect()
        };
        let with = labels(true);
        let without = labels(false);
        for label in PIXEL_ONLY {
            assert!(with.iter().any(|l| l == label), "{label} missing with pixel");
            assert!(!without.iter().any(|l| l == label), "{label} shown without pixel");
        }
        assert!(find_item(&cfg, false, "Appearance", "Glow").is_some());
    }

    #[test]
    fn shows_desktop_only_settings_in_the_desktop_app_only() {
        let cfg = Config::default();
        let labels = |pixel: bool, desktop: bool| -> Vec<String> {
            sections_for(&cfg, pixel, desktop).into_iter().flat_map(|s| s.items).map(|i| i.label).collect()
        };
        for label in DESKTOP_ONLY {
            assert!(labels(true, true).iter().any(|l| l == label), "{label} missing on the desktop");
            assert!(!labels(true, false).iter().any(|l| l == label), "{label} shown in the terminal");
            assert!(!labels(false, false).iter().any(|l| l == label), "{label} shown in the terminal");
        }
    }

    #[test]
    fn keeps_cover_caching_in_the_cache_section() {
        let cfg = Config::default();
        let secs = sections_for(&cfg, true, true);
        let labels = |title: &str| -> Vec<String> { secs.iter().find(|s| s.title == title).unwrap().items.iter().map(|i| i.label.clone()).collect() };
        let cache = labels("Cache");
        let covers = labels(ANIMATED_COVERS_SECTION);
        for label in ["Cover caching", "Cover cache size", "Remember missing covers for", CLEAR_COVERS_LABEL] {
            assert!(cache.iter().any(|l| l == label), "{label} missing from Cache");
            assert!(!covers.iter().any(|l| l == label), "{label} still in {ANIMATED_COVERS_SECTION}");
        }
        assert_eq!(cache[..3], ["Cache lyrics", "Keep cached lyrics for", "Clear cache"]);
        assert!(covers.iter().any(|l| l == "Cover quality"));
    }

    #[test]
    fn reopens_where_settings_were_left() {
        let mut cfg = Config::default();
        let at = Instant::now();
        let back = |cfg: &Config, after: u64| {
            let left = SettingsState {
                section: 0,
                item: 2,
                page: Some(crate::providers::lrcred::ID.into()),
                editing: Some(TextEdit::new("draft")),
                confirm: Some(SettingsAction::ClearCache),
                search: Search { edit: TextEdit::new("glow"), ..Search::default() },
                pixel: true,
            };
            SettingsState::reopen(Some((left, at)), cfg, true, at + Duration::from_secs(after))
        };
        let st = back(&cfg, 10);
        assert_eq!((st.section, st.item, st.page.as_deref()), (0, 2, Some(crate::providers::lrcred::ID)));
        assert!(st.editing.is_none() && st.confirm.is_none() && !st.search.active());
        assert_eq!(back(&cfg, 30).item, 2);
        assert_eq!(back(&cfg, 31).item, 0);
        cfg.controls.remember_settings_secs = 120;
        assert_eq!(back(&cfg, 90).item, 2);
        cfg.controls.remember_settings = false;
        let st = back(&cfg, 1);
        assert_eq!((st.section, st.item, st.page), (0, 0, None));
        assert_eq!(SettingsState::reopen(None, &Config::default(), true, at).item, 0);
    }

    #[test]
    fn clamps_cache_ttl() {
        let mut cfg = Config::default();
        cfg.cache.ttl_days = 30;
        let mut st = SettingsState::new(true);
        st.section = sections(&cfg, true).iter().position(|s| s.title == "Cache").unwrap();
        st.item = 1;
        handle_key(&mut st, &mut cfg, key(KeyCode::Right, KeyModifiers::NONE));
        assert_eq!(cfg.cache.ttl_days, 30);
    }
}
