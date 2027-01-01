use crate::config::{Config, NDI_RATES, NDI_SCALE, NDI_SIDE, NDI_SOURCE, NdiBackground, NdiConfig, NdiPart, NdiResolution};
use crate::ui::settings::{Item, Kind, Section, nearest, setting};

pub const SECTION: &str = "NDI";
pub const SWITCH_LABEL: &str = "NDI output";
pub const AFTER: &str = "Window";

pub const SUPPORTED: bool = cfg!(not(windows));

pub fn switch() -> Item {
    setting(
        "ndi.enabled",
        SWITCH_LABEL,
        "Stream a fullscreen view of Rhylo over the network for OBS and other NDI receivers, starting with the app. It looks like the app and follows its settings, but never shows settings, menus or messages. On adds an NDI page to the settings. Needs the NDI runtime.",
        Kind::Toggle {
            get: |c| c.ndi.enabled,
            set: |c, v| c.ndi.enabled = v,
        },
    )
}

pub fn section(cfg: &Config) -> Section {
    let mut items = items();
    if cfg.ndi.resolution != NdiResolution::Custom {
        items.retain(|i| !matches!(i.key, "ndi.width" | "ndi.height"));
    }
    Section { title: SECTION, items }
}

fn part(key: &'static str, label: &str, what: &str, get: fn(&Config) -> usize, set: fn(&mut Config, usize)) -> Item {
    setting(
        key,
        label,
        &format!("{what} App shows it when the app does."),
        Kind::Choice {
            options: &["App", "On", "Off"],
            get,
            set,
        },
    )
}

fn index(part: NdiPart) -> usize {
    NdiPart::ALL.iter().position(|p| *p == part).unwrap_or(0)
}

fn pick(i: usize) -> NdiPart {
    NdiPart::ALL[i.min(NdiPart::ALL.len() - 1)]
}

pub fn items() -> Vec<Item> {
    vec![
        setting(
            "ndi.source",
            "Source name",
            "The name receivers list this stream under, after the name of this computer. A new name restarts the stream.",
            Kind::Text {
                get: |c| c.ndi.source.clone(),
                set: |c, v| c.ndi.source = NdiConfig::clean_source(&v),
                secret: false,
                placeholder: NDI_SOURCE,
                folder: false,
            },
        ),
        setting(
            "ndi.resolution",
            "Resolution",
            "Size of the picture before scaling. Custom adds a width and a height.",
            Kind::Choice {
                options: &["1280x720", "1920x1080", "2560x1440", "3840x2160", "1080x1920", "Custom"],
                get: |c| NdiResolution::ALL.iter().position(|r| *r == c.ndi.resolution).unwrap_or(1),
                set: |c, i| c.ndi.resolution = NdiResolution::ALL[i.min(NdiResolution::ALL.len() - 1)],
            },
        ),
        setting(
            "ndi.width",
            "Width",
            "Width of the picture in pixels, for the custom resolution.",
            Kind::Number {
                min: *NDI_SIDE.start() as f64,
                max: *NDI_SIDE.end() as f64,
                step: 8.0,
                decimals: 0,
                unit: "px",
                get: |c| c.ndi.width as f64,
                set: |c, v| c.ndi.width = v as u32,
            },
        ),
        setting(
            "ndi.height",
            "Height",
            "Height of the picture in pixels, for the custom resolution.",
            Kind::Number {
                min: *NDI_SIDE.start() as f64,
                max: *NDI_SIDE.end() as f64,
                step: 8.0,
                decimals: 0,
                unit: "px",
                get: |c| c.ndi.height as f64,
                set: |c, v| c.ndi.height = v as u32,
            },
        ),
        setting(
            "ndi.fps",
            "Frame rate",
            "Frames sent every second while a receiver is connected. The app's own frame rate limit doesn't apply here.",
            Kind::Choice {
                options: &["24 fps", "25 fps", "30 fps", "50 fps", "60 fps", "120 fps"],
                get: |c| nearest(&NDI_RATES, c.ndi.fps),
                set: |c, i| c.ndi.fps = NDI_RATES[i.min(NDI_RATES.len() - 1)],
            },
        ),
        setting(
            "ndi.scale",
            "Scale",
            "Multiplies the resolution and everything in the picture, like a display scale. 2 sends 1920x1080 as 3840x2160 with the same layout.",
            Kind::Number {
                min: *NDI_SCALE.start() as f64,
                max: *NDI_SCALE.end() as f64,
                step: 0.25,
                decimals: 2,
                unit: "×",
                get: |c| c.ndi.scale as f64,
                set: |c, v| c.ndi.scale = v as f32,
            },
        ),
        setting(
            "ndi.background",
            "Background",
            "App sends the same background as the app. Transparent leaves it out, to lay the lyrics over other sources in OBS.",
            Kind::Choice {
                options: &["App", "Transparent"],
                get: |c| (c.ndi.background == NdiBackground::Transparent) as usize,
                set: |c, i| c.ndi.background = if i == 1 { NdiBackground::Transparent } else { NdiBackground::App },
            },
        ),
        setting(
            "ndi.hideWhenIdle",
            "Hide when nothing plays",
            "Fade the picture out while the music is paused or a song has no lyrics. Receivers then get an empty, transparent picture.",
            Kind::Toggle {
                get: |c| c.ndi.hide_when_idle,
                set: |c, v| c.ndi.hide_when_idle = v,
            },
        ),
        part("ndi.cover", "Cover", "The album cover, with its animated artwork.", |c| index(c.ndi.cover), |c, i| c.ndi.cover = pick(i)),
        part("ndi.title", "Song details", "Title, artist, album and where the lyrics came from.", |c| index(c.ndi.title), |c, i| c.ndi.title = pick(i)),
        part("ndi.progress", "Song progress", "The progress bar with the times.", |c| index(c.ndi.progress), |c, i| c.ndi.progress = pick(i)),
        part("ndi.buttons", "Playback buttons", "Play, skip, shuffle and repeat, as a picture of their state.", |c| index(c.ndi.buttons), |c, i| c.ndi.buttons = pick(i)),
        part("ndi.volume", "Volume", "The volume slider, when the player has one.", |c| index(c.ndi.volume), |c, i| c.ndi.volume = pick(i)),
        part("ndi.lyrics", "Lyrics", "The lyrics themselves. Off leaves a picture of the song alone.", |c| index(c.ndi.lyrics), |c, i| c.ndi.lyrics = pick(i)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::settings::sections_for;

    fn titles(cfg: &Config, desktop: bool) -> Vec<&'static str> {
        sections_for(cfg, true, desktop).iter().map(|s| s.title).collect()
    }

    #[test]
    fn the_page_is_only_there_while_ndi_is_on() {
        let mut cfg = Config::default();
        assert!(!cfg.ndi.enabled);
        assert!(!titles(&cfg, true).contains(&SECTION));
        cfg.ndi.enabled = true;
        if SUPPORTED {
            let on = titles(&cfg, true);
            let at = on.iter().position(|t| *t == SECTION).unwrap();
            assert_eq!(on[at - 1], AFTER);
        }
        assert!(!titles(&cfg, false).contains(&SECTION));
    }

    #[test]
    fn width_and_height_show_for_a_custom_resolution() {
        let mut cfg = Config::default();
        let keys = |cfg: &Config| section(cfg).items.iter().map(|i| i.key).collect::<Vec<_>>();
        assert!(!keys(&cfg).contains(&"ndi.width"));
        cfg.ndi.resolution = NdiResolution::Custom;
        assert!(keys(&cfg).contains(&"ndi.width") && keys(&cfg).contains(&"ndi.height"));
        cfg.ndi.width = 9000;
        cfg.ndi.height = 1;
        assert_eq!(cfg.ndi.size(), (4096, 64));
        cfg.ndi.resolution = NdiResolution::Vertical;
        assert_eq!(cfg.ndi.size(), (1080, 1920));
    }

    #[test]
    fn the_open_page_stays_put_when_the_ndi_page_comes_and_goes() {
        if !SUPPORTED {
            return;
        }
        let off = Config::default();
        let mut on = Config::default();
        on.ndi.enabled = true;
        let (without, with) = (sections_for(&off, true, true), sections_for(&on, true, true));
        let at = |secs: &[Section], title: &str| secs.iter().position(|s| s.title == title).unwrap();
        let mut state = crate::ui::settings::SettingsState::new(true);
        state.section = at(&without, "Cache");
        state.item = 1;
        state.resettle(&without, &with);
        assert_eq!((state.section, state.item), (at(&with, "Cache"), 1));
        state.section = at(&with, SECTION);
        state.item = 3;
        state.resettle(&with, &without);
        assert_eq!(state.section, at(&without, AFTER));
        assert_eq!(without[state.section].items[state.item].label, SWITCH_LABEL);
    }

    #[test]
    fn source_names_are_cleaned_up() {
        let mut cfg = NdiConfig::default();
        assert_eq!(cfg.source_name(), "Rhylo");
        cfg.source = NdiConfig::clean_source("  Stage\n lyrics ");
        assert_eq!(cfg.source_name(), "Stage lyrics");
        cfg.source = "\t".into();
        assert_eq!(cfg.source_name(), "Rhylo");
    }

    #[test]
    fn every_key_reads_back_what_the_command_line_sets() {
        if !SUPPORTED {
            return;
        }
        let mut cfg = Config::default();
        for (key, value) in [("ndi.enabled", "on"), ("ndi.resolution", "3840x2160"), ("ndi.fps", "50"), ("ndi.scale", "1.5"), ("ndi.background", "transparent"), ("ndi.cover", "off"), ("ndi.lyrics", "app"), ("ndi.width", "640")] {
            let s = crate::setting_keys::find(key).unwrap();
            crate::setting_keys::apply(&mut cfg, &s.item, value).unwrap();
        }
        assert!(cfg.ndi.enabled);
        assert_eq!((cfg.ndi.size(), cfg.ndi.fps, cfg.ndi.scale), ((3840, 2160), 50, 1.5));
        assert_eq!((cfg.ndi.background, cfg.ndi.cover, cfg.ndi.lyrics), (NdiBackground::Transparent, NdiPart::Off, NdiPart::App));
        assert_eq!(cfg.ndi.width, 640);
    }
}
