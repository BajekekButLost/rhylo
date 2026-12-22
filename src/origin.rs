use std::ffi::OsString;
use std::path::Path;
use std::sync::OnceLock;

pub const MARKER: &str = "share/rhylo/origin";
pub const WINDOWS_MARKER: &str = "rhylo-origin";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Pacman,
    Rpm,
    Deb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Package {
    Portable,
    Setup { machine: bool },
    Msi { machine: bool },
}

impl Package {
    pub fn marker(self) -> &'static str {
        match self {
            Package::Portable => "portable",
            Package::Setup { machine: false } => "setup-user",
            Package::Setup { machine: true } => "setup-machine",
            Package::Msi { .. } => "msi",
        }
    }

    pub fn machine(self) -> bool {
        matches!(self, Package::Setup { machine: true } | Package::Msi { machine: true })
    }

    fn read(marker: &str) -> Option<Self> {
        [Package::Portable, Package::Setup { machine: false }, Package::Setup { machine: true }, Package::Msi { machine: false }]
            .into_iter()
            .find(|p| p.marker() == marker)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Windows(Package),
    Dev,
    Standalone,
    AppImage,
    Flatpak { user: bool },
    Nix,
    Release(Manager),
    Aur { bin: bool },
    Copr,
    System,
}

pub fn current() -> Origin {
    static ORIGIN: OnceLock<Origin> = OnceLock::new();
    *ORIGIN.get_or_init(|| {
        let exe = std::env::current_exe().ok().map(|e| crate::tools::real_path(&e).unwrap_or(e));
        #[cfg(windows)]
        return exe.as_deref().map_or(Origin::Windows(Package::Portable), on_windows);
        #[cfg(not(windows))]
        detect(exe.as_deref(), &|k| std::env::var_os(k), &|p| std::fs::read_to_string(p).ok())
    })
}

#[cfg(windows)]
fn on_windows(exe: &Path) -> Origin {
    if crate::update::is_dev_build(exe) {
        return Origin::Dev;
    }
    let dir = exe.parent().unwrap_or(exe);
    let package = std::fs::read_to_string(dir.join(WINDOWS_MARKER)).ok().and_then(|m| Package::read(m.trim()));
    Origin::Windows(match package.unwrap_or(Package::Portable) {
        Package::Msi { .. } => Package::Msi { machine: crate::win::msi::for_everyone(dir) },
        other => other,
    })
}

pub fn detect(exe: Option<&Path>, env: &dyn Fn(&str) -> Option<OsString>, read: &dyn Fn(&Path) -> Option<String>) -> Origin {
    if env("APPIMAGE").is_some_and(|v| !v.is_empty()) {
        return Origin::AppImage;
    }
    let info = read(Path::new("/.flatpak-info"));
    if info.is_some() || env("FLATPAK_ID").is_some_and(|v| !v.is_empty()) {
        return Origin::Flatpak { user: info.as_deref().is_some_and(flatpak_user) };
    }
    let Some(exe) = exe else { return Origin::Standalone };
    if crate::update::is_dev_build(exe) {
        return Origin::Dev;
    }
    if exe.starts_with("/nix/store") {
        return Origin::Nix;
    }
    let prefix = exe.parent().and_then(Path::parent);
    if let Some(origin) = prefix.and_then(|p| read(&p.join(MARKER))).and_then(|m| from_marker(m.trim())) {
        return origin;
    }
    match exe.parent().and_then(Path::to_str) {
        Some("/usr/bin" | "/usr/sbin" | "/bin" | "/sbin") => Origin::System,
        _ => Origin::Standalone,
    }
}

fn from_marker(marker: &str) -> Option<Origin> {
    Some(match marker {
        "github-pacman" => Origin::Release(Manager::Pacman),
        "github-rpm" => Origin::Release(Manager::Rpm),
        "github-deb" => Origin::Release(Manager::Deb),
        "aur" => Origin::Aur { bin: false },
        "aur-bin" => Origin::Aur { bin: true },
        "copr" => Origin::Copr,
        _ => return None,
    })
}

fn flatpak_user(info: &str) -> bool {
    info.lines()
        .filter_map(|l| l.trim().strip_prefix("app-path="))
        .any(|p| p.contains("/.local/share/flatpak/"))
}

pub fn on_path(tool: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join(tool).is_file()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Consent {
    pub before: &'static str,
    pub during: &'static str,
    pub after: &'static str,
}

impl Origin {
    pub fn asset_name(self, tag: &str, arch: &str) -> Option<String> {
        let ext = match self {
            Origin::Standalone => return Some(format!("rhylo-{tag}-{arch}-linux")),
            Origin::Windows(Package::Msi { .. }) => return Some(format!("rhylo-{tag}-{arch}-windows.msi")),
            Origin::Windows(_) => return Some(format!("rhylo-{tag}-{arch}-windows-setup.exe")),
            Origin::Release(Manager::Pacman) => "pkg.tar.zst",
            Origin::Release(Manager::Rpm) => "rpm",
            Origin::Release(Manager::Deb) => "deb",
            Origin::Flatpak { .. } => "flatpak",
            Origin::AppImage => "AppImage",
            _ => return None,
        };
        Some(format!("rhylo-{tag}-{arch}.{ext}"))
    }

    pub fn installs(self) -> bool {
        matches!(self, Origin::Standalone | Origin::Release(_) | Origin::Windows(_))
    }

    pub fn auto_installs(self) -> bool {
        self == Origin::Standalone || matches!(self, Origin::Windows(p) if !p.machine())
    }

    pub fn consent(self) -> Option<Consent> {
        match self {
            Origin::Release(_) => Some(Consent {
                before: "asking for your password",
                during: "confirm with your password",
                after: "You'll be asked for your password.",
            }),
            Origin::Windows(p) if p.machine() => Some(Consent {
                before: "asking for permission",
                during: "confirm the Windows prompt",
                after: "Windows will ask for permission.",
            }),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Origin::Dev => "a development build",
            Origin::Windows(Package::Portable) => "the portable version",
            Origin::Windows(Package::Setup { .. }) => "the Windows installer",
            Origin::Windows(Package::Msi { .. }) => "the MSI package",
            Origin::Standalone => "the Rhylo installer",
            Origin::AppImage => "an AppImage",
            Origin::Flatpak { .. } => "a Flatpak",
            Origin::Nix => "Nix",
            Origin::Release(Manager::Pacman) => "the pacman package",
            Origin::Release(Manager::Rpm) => "the RPM package",
            Origin::Release(Manager::Deb) => "the Debian package",
            Origin::Aur { .. } => "the AUR",
            Origin::Copr => "the Fedora COPR",
            Origin::System => "your system's package manager",
        }
    }

    pub fn command(self, asset: Option<&str>) -> Option<String> {
        match self {
            Origin::Flatpak { user } => {
                let scope = if user { "--user " } else { "" };
                Some(format!("flatpak install {scope}--reinstall ~/Downloads/{}", asset?))
            }
            Origin::Aur { bin } => {
                let helper = if !on_path("yay") && on_path("paru") { "paru" } else { "yay" };
                Some(format!("{helper} -Syu {}", if bin { "rhylo-bin" } else { "rhylo" }))
            }
            Origin::Copr => Some("sudo dnf upgrade --refresh rhylo".into()),
            _ => None,
        }
    }

    pub fn advice(self) -> &'static str {
        match self {
            Origin::Dev => "This is a development build, update it with git pull and cargo build.",
            Origin::AppImage => "AppImages don't update themselves. Download the new AppImage and use it in place of this one.",
            Origin::Flatpak { .. } => "Download the new .flatpak, then reinstall it with this command.",
            Origin::Nix => "Rhylo is managed by Nix. Update your flake input or channel to get it.",
            Origin::Aur { .. } => "Rhylo came from the AUR. Update it with your AUR helper using this command.",
            Origin::Copr => "Rhylo came from the Fedora COPR. Update it with dnf using this command.",
            Origin::System => "Rhylo was installed by your system's package manager. Update it from there.",
            Origin::Windows(_) => "This release has no Windows download yet. Try again in a while.",
            Origin::Standalone | Origin::Release(_) => "There is no prebuilt package for this system yet. Rerun install.sh with --from-source to build it.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn run(exe: &str, env: &[(&str, &str)], files: &[(&str, &str)]) -> Origin {
        let env: HashMap<String, OsString> = env.iter().map(|(k, v)| (k.to_string(), OsString::from(v))).collect();
        let files: HashMap<PathBuf, String> = files.iter().map(|(k, v)| (PathBuf::from(k), v.to_string())).collect();
        detect(Some(Path::new(exe)), &|k| env.get(k).cloned(), &|p| files.get(p).cloned())
    }

    #[test]
    fn tells_install_methods_apart() {
        assert_eq!(run("/home/me/.local/bin/rhylo", &[], &[]), Origin::Standalone);
        assert_eq!(run("/opt/tools/rhylo", &[], &[]), Origin::Standalone);
        assert_eq!(run("/home/me/rhylo/target/debug/rhylo", &[], &[]), Origin::Dev);
        assert_eq!(run("/tmp/.mount_rhyloX/usr/bin/rhylo", &[("APPIMAGE", "/home/me/Rhylo.AppImage")], &[]), Origin::AppImage);
        assert_eq!(run("/app/bin/rhylo", &[("FLATPAK_ID", "com.Bajekek.Rhylo")], &[]), Origin::Flatpak { user: false });
        assert_eq!(
            run("/app/bin/rhylo", &[], &[("/.flatpak-info", "[Instance]\napp-path=/home/me/.local/share/flatpak/app/com.Bajekek.Rhylo/x86_64/master/abc/files\n")]),
            Origin::Flatpak { user: true }
        );
        assert_eq!(run("/nix/store/abc-rhylo-1.2.2/bin/.rhylo-wrapped", &[], &[]), Origin::Nix);
        assert_eq!(run("/usr/bin/rhylo", &[], &[]), Origin::System);
        assert_eq!(run("/usr/bin/rhylo", &[], &[("/usr/share/rhylo/origin", "github-deb\n")]), Origin::Release(Manager::Deb));
        assert_eq!(run("/usr/bin/rhylo", &[], &[("/usr/share/rhylo/origin", "github-pacman")]), Origin::Release(Manager::Pacman));
        assert_eq!(run("/usr/bin/rhylo", &[], &[("/usr/share/rhylo/origin", "github-rpm")]), Origin::Release(Manager::Rpm));
        assert_eq!(run("/usr/bin/rhylo", &[], &[("/usr/share/rhylo/origin", "aur-bin")]), Origin::Aur { bin: true });
        assert_eq!(run("/usr/bin/rhylo", &[], &[("/usr/share/rhylo/origin", "aur")]), Origin::Aur { bin: false });
        assert_eq!(run("/usr/bin/rhylo", &[], &[("/usr/share/rhylo/origin", "copr")]), Origin::Copr);
        assert_eq!(run("/usr/bin/rhylo", &[], &[("/usr/share/rhylo/origin", "mystery")]), Origin::System);
    }

    #[test]
    fn names_release_assets() {
        assert_eq!(Origin::Standalone.asset_name("v1.2.2", "x86_64").as_deref(), Some("rhylo-v1.2.2-x86_64-linux"));
        assert_eq!(Origin::Release(Manager::Pacman).asset_name("v1.2.2", "aarch64").as_deref(), Some("rhylo-v1.2.2-aarch64.pkg.tar.zst"));
        assert_eq!(Origin::Release(Manager::Deb).asset_name("v1.2.2", "x86_64").as_deref(), Some("rhylo-v1.2.2-x86_64.deb"));
        assert_eq!(Origin::Flatpak { user: true }.asset_name("v1.2.2", "x86_64").as_deref(), Some("rhylo-v1.2.2-x86_64.flatpak"));
        assert_eq!(Origin::AppImage.asset_name("v1.2.2", "x86_64").as_deref(), Some("rhylo-v1.2.2-x86_64.AppImage"));
        assert_eq!(Origin::Copr.asset_name("v1.2.2", "x86_64"), None);
        let windows = |p| Origin::Windows(p).asset_name("v1.2.2", "x86_64").unwrap();
        assert_eq!(windows(Package::Portable), "rhylo-v1.2.2-x86_64-windows-setup.exe");
        assert_eq!(windows(Package::Setup { machine: true }), "rhylo-v1.2.2-x86_64-windows-setup.exe");
        assert_eq!(windows(Package::Msi { machine: false }), "rhylo-v1.2.2-x86_64-windows.msi");
        assert_eq!(
            Origin::Flatpak { user: true }.command(Some("rhylo-v1.2.2-x86_64.flatpak")).as_deref(),
            Some("flatpak install --user --reinstall ~/Downloads/rhylo-v1.2.2-x86_64.flatpak")
        );
        assert_eq!(Origin::Copr.command(None).as_deref(), Some("sudo dnf upgrade --refresh rhylo"));
        assert!(Origin::Release(Manager::Rpm).installs() && !Origin::Release(Manager::Rpm).auto_installs());
        assert!(!Origin::AppImage.installs() && !Origin::Flatpak { user: false }.installs());
    }

    #[test]
    fn windows_copies_update_quietly_unless_they_belong_to_everyone() {
        for (package, quiet) in [
            (Package::Portable, true),
            (Package::Setup { machine: false }, true),
            (Package::Msi { machine: false }, true),
            (Package::Setup { machine: true }, false),
            (Package::Msi { machine: true }, false),
        ] {
            let origin = Origin::Windows(package);
            assert!(origin.installs());
            assert_eq!((origin.auto_installs(), origin.consent().is_none()), (quiet, quiet), "{package:?}");
        }
        assert_eq!(Package::read("setup-machine"), Some(Package::Setup { machine: true }));
        assert_eq!(Package::read("mystery"), None);
    }
}
