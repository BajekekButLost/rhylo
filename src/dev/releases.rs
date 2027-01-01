use crate::origin::{Manager, Origin};
use crate::release_notes::parse;
use crate::update::{Asset, Notes, REPO, Release};

const VERSION: &str = "99.0.0";
const SIZE: u64 = 48 * 1024 * 1024;
const NOTES: &str = "### Features\n- **Test release** to look at the update dialog\n- Nothing is downloaded or installed\n\n### Fixes\n- A `code` word and a longer note that has to wrap onto a second line in a narrow window\n";

pub fn release(origin: Origin) -> Release {
    let tag = format!("v{VERSION}");
    let url = format!("https://github.com/{REPO}/releases");
    let name = origin.asset_name(&tag, "x86_64");
    Release {
        version: VERSION.into(),
        url: url.clone(),
        summary: "Test release.".into(),
        asset: name.map(|name| Asset {
            name,
            url: url.clone(),
            size: SIZE,
        }),
        notes: vec![notes(VERSION, &url, NOTES)],
        origin,
        tag,
    }
}

pub fn own() -> Release {
    release(if cfg!(windows) { Origin::Windows(crate::origin::Package::Portable) } else { Origin::Standalone })
}

pub fn package() -> Release {
    release(Origin::Release(Manager::Pacman))
}

pub fn flatpak() -> Release {
    release(Origin::Flatpak { user: true })
}

pub fn app_image() -> Release {
    release(Origin::AppImage)
}

pub fn far_behind() -> Release {
    let mut release = own();
    let long: String = (1..=14).map(|i| format!("- Note number {i} with enough words to fill a line and reach the one below it\n")).collect();
    let url = release.url.clone();
    release.notes = (0..8).map(|i| notes(&format!("{}.0.0", 99 - i), &url, &format!("### Features\n{long}\n### Fixes\n{long}"))).collect();
    release
}

fn notes(version: &str, url: &str, text: &str) -> Notes {
    Notes {
        version: version.into(),
        url: url.into(),
        date: None,
        blocks: parse(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_cover_every_way_to_update() {
        assert!(own().installable() && package().installable());
        assert!(!flatpak().installable() && !app_image().installable());
        assert!(far_behind().notes.len() > 5);
    }
}
