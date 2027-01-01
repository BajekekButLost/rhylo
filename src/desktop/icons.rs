pub const FAMILY: &str = "lucide";

pub const FONT: &[u8] = include_bytes!("../../assets/fonts/lucide/lucide.ttf");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Icon(pub char);

impl Icon {
    pub const PLAY: Icon = Icon('\u{e13c}');
    pub const PAUSE: Icon = Icon('\u{e12e}');
    pub const SHUFFLE: Icon = Icon('\u{e15e}');
    pub const REPEAT: Icon = Icon('\u{e146}');
    pub const REPEAT_ONE: Icon = Icon('\u{e1fd}');
    pub const VOLUME_LOW: Icon = Icon('\u{e1aa}');
    pub const VOLUME_HIGH: Icon = Icon('\u{e1ab}');
    pub const VOLUME_MUTED: Icon = Icon('\u{e1ac}');
    pub const SETTINGS: Icon = Icon('\u{e154}');
    pub const LIBRARY: Icon = Icon('\u{e54e}');
    pub const SYNCS: Icon = Icon('\u{e55a}');
    pub const CLOSE: Icon = Icon('\u{e1b2}');
    pub const CHECK: Icon = Icon('\u{e06c}');
    pub const CHEVRON_RIGHT: Icon = Icon('\u{e06f}');
    pub const CHEVRON_LEFT: Icon = Icon('\u{e06e}');
    pub const PLUS: Icon = Icon('\u{e13d}');
    pub const MUSIC: Icon = Icon('\u{e122}');
    pub const VOCALS: Icon = Icon('\u{e349}');
    pub const PALETTE: Icon = Icon('\u{e1dd}');
    pub const SPARKLES: Icon = Icon('\u{e412}');
    pub const WINDOW: Icon = Icon('\u{e426}');
    pub const SCROLL: Icon = Icon('\u{e45f}');
    pub const TIMER: Icon = Icon('\u{e1e0}');
    pub const CONTROLS: Icon = Icon('\u{e0df}');
    pub const DATABASE: Icon = Icon('\u{e0ad}');
    pub const UPDATE: Icon = Icon('\u{e4e5}');
    pub const INFO: Icon = Icon('\u{e0f9}');
    pub const LAYERS: Icon = Icon('\u{e52a}');
    pub const LOCK: Icon = Icon('\u{e10b}');
    pub const PLAYER: Icon = Icon('\u{e0f1}');
    pub const CHEVRON_UP: Icon = Icon('\u{e070}');
    pub const CHEVRON_DOWN: Icon = Icon('\u{e06d}');
    pub const TRASH: Icon = Icon('\u{e18d}');
    pub const RESET: Icon = Icon('\u{e148}');
    pub const TRANSLATION: Icon = Icon('\u{e0fe}');
    pub const ROMANIZATION: Icon = Icon('\u{e3d9}');
    pub const MAXIMIZE: Icon = Icon('\u{e112}');
    pub const MINIMIZE: Icon = Icon('\u{e11a}');
    pub const STOP: Icon = Icon('\u{e167}');
    pub const RADAR: Icon = Icon('\u{e497}');
    pub const DOCK_RIGHT: Icon = Icon('\u{e432}');
    pub const UNDOCK: Icon = Icon('\u{e434}');
    pub const DOCK_BOTTOM: Icon = Icon('\u{e42d}');
    pub const UNDOCK_BOTTOM: Icon = Icon('\u{e42f}');
    pub const COLLAPSE: Icon = Icon('\u{e072}');
    pub const EXPAND: Icon = Icon('\u{e073}');
    pub const DOWNLOAD: Icon = Icon('\u{e0b2}');
    pub const EXTERNAL: Icon = Icon('\u{e0b9}');
    pub const ARROW_RIGHT: Icon = Icon('\u{e049}');
    pub const RESTART: Icon = Icon('\u{e149}');
    pub const RETRY: Icon = Icon('\u{e145}');
    pub const BELL_OFF: Icon = Icon('\u{e05a}');
    pub const FILM: Icon = Icon('\u{e0d0}');
    pub const COPY: Icon = Icon('\u{e09e}');
    pub const SEARCH: Icon = Icon('\u{e151}');
    pub const GAUGE: Icon = Icon('\u{e1bf}');
    pub const BROADCAST: Icon = Icon('\u{e142}');
    pub const ACTIVITY: Icon = Icon('\u{e038}');
    pub const ROCKET: Icon = Icon('\u{e286}');
    pub const MESSAGE: Icon = Icon('\u{e117}');
    pub const SHIELD: Icon = Icon('\u{e1ff}');
    pub const IMAGE: Icon = Icon('\u{e0f6}');
    pub const LOGS: Icon = Icon('\u{e5f4}');
    pub const MICROSCOPE: Icon = Icon('\u{e2e4}');
    pub const SCAN: Icon = Icon('\u{e257}');
    pub const REPORT: Icon = Icon('\u{e086}');
    pub const SNOWFLAKE: Icon = Icon('\u{e165}');
    pub const STEP: Icon = Icon('\u{e3ea}');
    #[cfg(any(windows, test))]
    pub const USER: Icon = Icon('\u{e19f}');
    #[cfg(any(windows, test))]
    pub const USERS: Icon = Icon('\u{e1a4}');
    #[cfg(any(windows, test))]
    pub const FOLDER: Icon = Icon('\u{e0d7}');

    pub fn section(title: &str) -> Icon {
        match title {
            "Providers" => Icon::LAYERS,
            "Player" => Icon::PLAYER,
            "Appearance" => Icon::PALETTE,
            "Scenery" => Icon::SPARKLES,
            "Window" => Icon::WINDOW,
            crate::ui::ndi_settings::SECTION => Icon::BROADCAST,
            "Performance" => Icon::GAUGE,
            "Animated covers" => Icon::FILM,
            "Scrolling" => Icon::SCROLL,
            "Lyrics" => Icon::VOCALS,
            "Sync" => Icon::TIMER,
            "Controls" => Icon::CONTROLS,
            "Cache" => Icon::DATABASE,
            "Updates" => Icon::UPDATE,
            _ => Icon::INFO,
        }
    }

    pub fn text(self) -> String {
        self.0.to_string()
    }
}
