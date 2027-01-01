<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/dark/banner.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/logo/light/banner.svg">
    <img src="assets/logo/light/banner.svg" alt="Rhylo" width="640">
  </picture>
</p>

# Rhylo

Synced lyrics for whatever is playing, on Linux and Windows. Rhylo follows your music player, finds word-synced lyrics for the song and animates them line by line, word by word, in a GPU-drawn window over a soft background made from the album's colours. Prefer the terminal? On Linux, `rhylo tui` shows the same lyrics there.

Rhylo used to be called Lyrminal. On its first start it brings over your Lyrminal settings, sync choices, offsets and library.

The GIFs below show the desktop app in fullscreen, with the Rise style on the left and Flow on the right:

<table>
  <tr>
    <td align="center" width="50%">
      <img src="assets/telegraph-ave.gif" alt="Rhylo showing word-synced lyrics for III. Telegraph Ave. by Childish Gambino" width="100%">
      <br>
      <a href="https://open.spotify.com/track/0fgosF2PWrYbyy9e7BclKz"><i>III. Telegraph Ave. ("Oakland" by Lloyd)</i> by Childish Gambino</a>
    </td>
    <td align="center" width="50%">
      <img src="assets/no-role-modelz.gif" alt="Rhylo showing word-synced lyrics for No Role Modelz by J. Cole" width="100%">
      <br>
      <a href="https://open.spotify.com/track/68Dni7IE4VyPkTOH9mRWHr"><i>No Role Modelz</i> by J. Cole</a>
    </td>
  </tr>
</table>

> [!WARNING]
> **This project is vibe-coded.** Almost all of the code was written by an AI coding assistant under my direction. It works for me, but it hasn't had the careful line-by-line review you'd expect from hand-written software. Read the code before you trust it with anything important.

> [!CAUTION]
> **There is no guarantee that this project will be maintained.** I may stop working on it at any time, and issues or pull requests may never get an answer. If a lyrics provider changes its API, things may just break.

> [!IMPORTANT]
> **Update to Rhylo 0.5.5 or later.** Spicy Lyrics is changing how apps get its lyrics. From December 14th, versions before 0.5.5 won't receive any syncs from Spicy Lyrics. The other providers keep working, but Spicy Lyrics' community syncs will be gone. Update from the app (Settings → Updates) or with `rhylo update`. See [Spicy Lyrics' human check](#spicy-lyrics-human-check) for what changes.

## Contents

- [Features](#features)
- [Requirements](#requirements)
- [Installation](#installation)
- [Quick start](#quick-start)
- [Command line](#command-line)
- [Key bindings](#key-bindings)
- [How lyrics are picked](#how-lyrics-are-picked)
- [How animated covers are found](#how-animated-covers-are-found)
- [Lyrics providers](#lyrics-providers)
- [Local library](#local-library)
- [Appearance](#appearance)
- [Timing and sync](#timing-and-sync)
- [Playback controls](#playback-controls)
- [Files](#files)
- [Troubleshooting](#troubleshooting)
- [Privacy](#privacy)
- [Credits](#credits)
- [Disclaimer](#disclaimer)
- [License](#license)

## Features

- **Follows your player**: over MPRIS on Linux, where it works best with [Spotifast](https://github.com/crmne/spotifast), and through the Windows media controls on Windows.
- **Word-, line- and unsynced lyrics** from six sources, all queried at the same time. The best sync wins.
- **A desktop window** (`rhylo`), drawn on the GPU:
  - **Scenery**: a background that lets the album's colours drift slowly behind the lyrics. It only uses the cover's colours, follows the colours of an animated cover as it plays, and rests while the music is paused.
  - **Animated covers**: albums with motion artwork on Apple Music play it in place of the still cover: square next to the lyrics, tall when the immersive cover fills its side of the window. Covers are saved to disk after the first play, or streamed every time if you prefer. Right-click → Choose animated artwork picks another one for the album, or lets you [add your own video or GIF](#choosing-the-animated-artwork).
  - **Glass everywhere**: settings, dialogs, menus, tooltips, the progress bar and every button are frosted glass with a soft rim light.
  - **Made for the mouse**: every feature has a button, the wheel scrolls whatever is under the pointer, a right-click opens a menu with the common actions, and icon buttons explain themselves in tooltips. A few standard shortcuts (`Ctrl+,`, `Esc`, `F11`, `Ctrl+Q`) sit on top.
  - **Status bar** with the logo (it takes on the cover's colours, like the one on the About page), the player (click it to pick another one from a pop-out menu), translation and romanization switches, Syncs, Library, Settings and fullscreen. A Rise / Flow switch and a background-vocals button can be added in Settings → Window.
  - **Focused dialogs**: the window behind an open dialog softly blurs and stays out of the way until you close it.
  - **Settings beside the lyrics**: snap settings to the right edge of the window (the bottom edge on narrow windows), where they blend into the background and the lyrics move next to them, so you see every change as you make it.
  - **Settings search**: type in the bar above the settings categories (or press `Ctrl+F`) to find any setting by its name, category, options or description. Click a result to jump straight to it.
  - **Proper text fields**: a movable cursor, selection with the mouse or `Shift`, `Ctrl+A`, copy, cut and paste.
  - **Smooth motion**: dialogs and menus scale in, settings pages slide, the cover crossfades between songs, and play/pause morphs.
  - **Depth of field**: lines further from the one being sung drift out of focus.
  - **Soft edges**: the lyrics fade out at the top and bottom instead of being cut off.
  - **Fullscreen** with `F11`, the button in the status bar, a double-click or your desktop's own fullscreen shortcut. The status bar steps aside, so only the song, its controls and the lyrics remain; move the pointer to the bottom-right corner and a fullscreen button fades in to leave again.
  - **Notifications** at the top, the bottom or any corner, always clear of the buttons.
  - **See-through window**: lower the window opacity and compositors such as Hyprland blur what is behind it.
  - Your own font, weight and lyrics size, a layout that splits the window into a song half and a lyrics half (either way round) or stacks them.
  - **Performance settings**: a frame rate limit up to 360 fps, even above your screen's refresh rate, a lower one while the window is unfocused, and a choice of what the CPU and the graphics card do.
  - **NDI output** (Linux only for now): stream a fullscreen view to OBS and other NDI receivers while you use the window for something else, with a live status page in the settings. See [NDI output](#ndi-output).
- **A terminal mode** (`rhylo tui`, Linux only for now) with two renderers:
  - **Pixel**: real fonts with blur, scaling and glow, drawn with the kitty graphics protocol (the GIFs above).
  - **Cell**: truecolor terminal text that works in any modern terminal. Rhylo falls back to it when the terminal can't show images.

  It has look presets that switch between the default "Rhylo" look and a "Spicy Lyrics" look in one go.
- **Two animation styles** in the window and the terminal: **Rise** (a per-word gradient wipe with glow and springy emphasis) and **Flow** (one soft edge sweeping the line, rippling scroll and flame emphasis).
- **Album-art theming**: lyrics and background take their colours from the album cover, with the cover shown next to the lyrics.
- **Duets, background vocals, translations and romanization** when the sync has them. Duet singers sit on opposite sides.
- **Interlude dots** during instrumental breaks.
- **Local library**: import your own syncs from a file, the clipboard or a URL, in [many formats](#local-library).
- **Per-track timing offsets**, set live while the song plays and remembered for next time.
- **Playback controls**: play/pause, seek, skip, shuffle and repeat (when the player supports them), scrub the progress bar and click a lyric to jump to it. Turn them off to keep Rhylo read-only.
- **Mouse support in the terminal**: wheel scrolling and clicking through lyrics, dialogs and settings. The terminal stays keyboard-first; the window is made for the mouse.
- **In-app settings** for everything, plus a guided welcome tour on first launch.
- **Cached lyrics**, so repeat plays need no requests.
- **In-app updates**: get told about new releases and install them without leaving Rhylo.
- **Command line**: change settings, providers and the local library from a shell, show what's playing in a status bar, start with temporary settings and update, all with `rhylo <command>`. See [CLI.md](CLI.md).

## Requirements

### Windows

- **Windows 11 on x86_64**. Windows 10 (version 1809 or later) should work too, but hasn't been tried.
- **A graphics card with DirectX 12**. Without one, Windows draws Rhylo on the processor, which works but is slow.
- **A music player that shows up in the Windows media controls** (the player in the quick settings): Spotify, browsers and most other players.
- **For Spicy Lyrics** (once it requires its human check): the Microsoft Edge WebView2 Runtime, which comes with Windows 11. Without it, Spicy Lyrics is skipped and the other providers keep working.

`ffmpeg` for animated covers comes with Rhylo. Only the window runs on Windows so far: `rhylo tui` and `rhylo widget` say they aren't supported there yet.

### Linux

- **A D-Bus session bus** (MPRIS).
- **For the window**: a Wayland or X11 desktop and a graphics driver with Vulkan or OpenGL ES 3 (Mesa, or the NVIDIA driver). With more than one GPU, Rhylo draws on the one your screens are plugged into, unless you pick another in Settings → Performance. A sans-serif font such as Inter, Adwaita Sans, Noto Sans or DejaVu Sans; any other font can be chosen in Settings → Window.
- **For `rhylo tui`**: a truecolor terminal. For the pixel renderer and cover art, the terminal also needs the kitty graphics protocol, such as kitty, Ghostty or WezTerm. It doesn't work inside tmux or screen. Without it, Rhylo uses the cell renderer and hides the settings that only work with images.
- **A music player that speaks MPRIS**: Spotifast, Spotify, most browsers, mpv with an MPRIS plugin, and so on.
- **Optional, for copying and for importing from the clipboard**: `wl-clipboard` (Wayland), `xclip` or `xsel`.
- **Optional, for animated covers**: `ffmpeg`. Without it the window shows the still cover. The Choose file button for your own artwork also needs a desktop portal (`xdg-desktop-portal` with a file chooser such as `xdg-desktop-portal-gtk`); dropping a file or typing its path works without one.
- **Optional, for NDI output**: the NDI runtime, `libndi.so.6` (NDI 5 works too), from [ndi.video](https://ndi.video) or your distribution, e.g. `ndi-sdk` on the AUR.
- **For Spicy Lyrics** (once it requires its human check): WebKitGTK 4.1 (`webkit2gtk-4.1` on Arch, `libwebkit2gtk-4.1-0` on Debian and Ubuntu). A systemd user session with zram or swap keeps its memory use low while idle. Without WebKitGTK, Spicy Lyrics is skipped and the other providers keep working. See [Spicy Lyrics' human check](#spicy-lyrics-human-check).

## Installation

Every release ships an installer and a portable zip for Windows x86_64, and prebuilt binaries, `.deb`, `.rpm` and pacman packages, a Flatpak bundle and an AppImage for Linux x86_64 and aarch64. Pick whichever suits your system; [Updating](#updating) explains how each one gets new versions.

### Windows

Download one of these from the [latest release](https://github.com/BajekekButLost/rhylo/releases/latest):

| File | What it is |
| --- | --- |
| `rhylo-vX.Y.Z-x86_64-windows-setup.exe` | The installer. It asks whether Rhylo is just for you or for everyone on the PC, where it should go and whether you want a desktop shortcut. Only installing for everyone needs an administrator |
| `rhylo-vX.Y.Z-x86_64-windows.zip` | The portable version. Unpack it anywhere you can write to and run `rhylo.exe` in the `Rhylo` folder |

Both keep your settings and library in your user folder (see [Files](#files)), so you can switch between them without losing anything.

The files aren't signed, so Windows may warn you about an unknown publisher or show "Windows protected your PC". Click More info → Run anyway to continue. `SHA256SUMS` in the same release lists the checksum of every file.

To remove an installed Rhylo, use Windows Settings → Apps → Installed apps. It asks whether to delete your settings, library and cache too. For the portable version, delete its folder.

The installer can also run without its window; see [CLI.md](CLI.md#the-windows-installer).

### Install script (Linux)

```sh
curl -fsSL https://raw.githubusercontent.com/BajekekButLost/rhylo/main/install.sh | sh
```

It downloads the latest release to `~/.local/bin/rhylo` and adds Rhylo to your app launcher with its icon. Where there's no prebuilt binary (anything other than Linux x86_64 and aarch64), it builds from source with `cargo` instead. Run the same command again to update, or [update from inside the app](#updating).

Pass options after `sh -s --`:

```sh
curl -fsSL https://raw.githubusercontent.com/BajekekButLost/rhylo/main/install.sh | sh -s -- --version v1.0.0 --dir ~/bin
```

| Option | What it does |
| --- | --- |
| `-v`, `--version <vX.Y.Z>` | Install a specific version instead of the latest |
| `-d`, `--dir <path>` | Install somewhere other than `~/.local/bin` |
| `-s`, `--from-source` | Build with `cargo` even when a prebuilt binary exists |
| `-f`, `--force` | Reinstall even if that version is already installed |
| `--no-desktop` | Skip the app launcher entry and icon |

`RHYLO_VERSION` and `RHYLO_INSTALL_DIR` work the same as `--version` and `--dir`.

### Linux packages

Download the package for your system from the [latest release](https://github.com/BajekekButLost/rhylo/releases/latest). The commands below use x86_64; on ARM, take the `aarch64` file instead. The packages need glibc 2.35 or newer (Debian 12, Ubuntu 22.04, Fedora 36 and later) and list the optional extras (WebKitGTK, `ffmpeg`, `wl-clipboard`) as recommended packages, or optional dependencies on Arch, which `pacman` doesn't install for you.

| System | File | Install with |
| --- | --- | --- |
| Debian, Ubuntu | `rhylo-vX.Y.Z-x86_64.deb` | `sudo apt install ./rhylo-v*-x86_64.deb` |
| Fedora | `rhylo-vX.Y.Z-x86_64.rpm` | `sudo dnf install ./rhylo-v*-x86_64.rpm` |
| Arch | `rhylo-vX.Y.Z-x86_64.pkg.tar.zst` | `sudo pacman -U rhylo-v*-x86_64.pkg.tar.zst` |

`SHA256SUMS` in the same release lists the checksum of every file.

### Fedora COPR

```sh
sudo dnf copr enable bajekek/rhylo
sudo dnf install rhylo
```

Rhylo is built from source for every release, and `dnf upgrade` keeps it up to date.

### Flatpak

```sh
flatpak install --user rhylo-v*-x86_64.flatpak
flatpak run com.Bajekek.Rhylo
```

The bundle runs on the GNOME runtime from Flathub, which Flatpak offers to install with it. It comes with `ffmpeg` and the clipboard tools, and it can read (but not write) files in your home folder, so local syncs outside it can't be imported.

### AppImage

```sh
chmod +x rhylo-v*-x86_64.AppImage
./rhylo-v*-x86_64.AppImage
```

### Nix

Rhylo has a flake for x86_64 and aarch64 Linux:

```sh
nix run github:BajekekButLost/rhylo
nix profile install github:BajekekButLost/rhylo
```

On NixOS, add the flake as an input and turn on its module:

```nix
{
  inputs.rhylo.url = "github:BajekekButLost/rhylo";

  outputs = { nixpkgs, rhylo, ... }: {
    nixosConfigurations.my-machine = nixpkgs.lib.nixosSystem {
      modules = [
        rhylo.nixosModules.default
        { programs.rhylo.enable = true; }
      ];
    };
  };
}
```

There's also `rhylo.overlays.default`, which adds `pkgs.rhylo`, and `nix develop` opens a shell with everything needed to build it.

### Prebuilt Linux binary

Download `rhylo-vX.Y.Z-x86_64-linux` (or `-aarch64-linux`) from the [latest release](https://github.com/BajekekButLost/rhylo/releases/latest), then:

```sh
chmod +x rhylo-v*-x86_64-linux
mv rhylo-v*-x86_64-linux ~/.local/bin/rhylo
rhylo --version
```

On Linux systems other than x86_64 and aarch64, build from source.

### From source

You need a recent stable Rust toolchain (edition 2024).

```sh
git clone https://github.com/BajekekButLost/rhylo.git
cd rhylo
cargo install --path . --locked
```

To update, pull and run the same `cargo install` command again.

On Windows you also need the Visual Studio Build Tools with the C++ workload, and either [NASM](https://www.nasm.us) or the environment variable `AWS_LC_SYS_PREBUILT_NASM=1`. A copy you build yourself doesn't come with `ffmpeg`, so animated covers need one on your `PATH`.

### Updating

Rhylo looks for a new release on GitHub when it starts and every 12 hours while it runs. When the start-up check finds one, the window opens an update dialog with the release notes of every version you would get, where you can update, choose later or skip that version. Later checks only say so and show "update vX.Y.Z" in the status bar; click that to open the same dialog. Settings → Updates shows the same release notes too. In the terminal, press `U` to open Settings → Updates and press Enter there to download it. The same button (or Enter) once more restarts into the new version. Otherwise the new version starts the next time you open Rhylo.

What updating does depends on how you installed Rhylo:

| Installed with | How it updates |
| --- | --- |
| Windows installer, just for you | Downloads the new version and replaces the running copy, without any prompts |
| Windows installer, for everyone | The same, but Windows asks for permission first |
| Windows portable zip | Replaces the program in its folder and leaves any other files there alone. Needs write access to the folder |
| Install script, prebuilt binary | Downloads the new binary for your system, checks it with `--version` and replaces the running copy. Needs write access to the folder Rhylo is in |
| `.deb`, `.rpm` or pacman package from GitHub | Downloads the new package and installs it with `apt-get`, `dnf` (or `rpm`) or `pacman`, asking for your password first |
| Fedora COPR | Shows `sudo dnf upgrade --refresh rhylo` to copy and run |
| Flatpak | Links the new `.flatpak` and copies the `flatpak install --reinstall` command that installs it |
| AppImage | Only tells you about the new version and links its release. Download the new AppImage and use it in place of the old one |
| Nix | Tells you to update your flake input or channel |
| Other package managers | Tells you to update from your package manager |
| `cargo build` (running from `target/`) | Doesn't update itself; pull and rebuild |

- **Check for updates** (on by default): turn it off and Rhylo never contacts GitHub on its own. Clicking "Rhylo update" (Enter in the terminal) still checks by hand.
- **Install updates automatically** (off by default): download and install a new release as soon as it is found. Only copies that update without a prompt do this: the install script, a prebuilt binary, the Windows portable zip and a Windows install that's just for you. The others wait for you.

From a shell, `rhylo update` does the same, and for copies from the install script, `rhylo update --from-source` builds the release on your machine with `cargo` instead. It also works where there's no prebuilt binary. See [CLI.md](CLI.md#rhylo-update) for its options.

## Quick start

1. Start your music player and play something.
2. Run `rhylo` to open the window, or `rhylo tui` to stay in the terminal. On Windows, open Rhylo from the Start menu, or run `rhylo.exe` if you use the portable version.
3. On the first launch, a welcome tour walks you through Rhylo.
   - In the window, it plays a demo song ("That's What I Like" by Bruno Mars) so you can try every look on real lyrics. Your own player is left alone until you finish, and nothing from the demo is cached. The tour sits beside the part of the window it's talking about and pushes the song and lyrics aside as it moves. It covers:
     - the lyric style (Rise or Flow),
     - the album cover: animated covers and how much of the window the cover fills,
     - the background (Drift, Still or Solid) with its motion, vibrance and dim,
     - the lyrics: size, font, alignment, glow and depth of field,
     - your music: the player to follow, the lyrics providers and a folder for your own syncs,
     - a summary of what you picked, then Start listening.

     Collapse the tour to watch the demo for a moment, or click a step in the progress bar to go back to it.
   - In `rhylo tui`, it covers what your terminal can show when it has no kitty graphics (with a warning if tmux, screen or missing truecolor is in the way), the main looks starting from a look preset, choosing a player, ordering the lyrics providers and, optionally, adding your own Spicy Lyrics key, a folder for your own syncs and the most useful keys.

   Coming from Lyrminal, the tour starts by offering to bring over your settings, sync choices and library. When an update brings a new tour, the window shows it once more, with Skip tour right next to Continue. You can skip it at any time and run it again from Settings → About → Welcome tour.
4. In the window, click Settings in the status bar (or press `Esc` or `Ctrl+,`) and right-click for more; `F11` switches to fullscreen. In the terminal, press `Esc` for settings and `?` for every key.

## Command line

```text
rhylo [options]             open the lyrics window
rhylo tui [options]         show the lyrics in this terminal
rhylo <command> [options]   change Rhylo from a shell
```

Commands:

- `tui`: start Rhylo in the terminal instead of a window.
- `settings`: read and change the settings.
- `providers`: order, turn on/off and configure the lyrics providers.
- `library`: add, list, change, remove and use the syncs in your local library.
- `now-playing`: print what's playing and the line being sung, once or continuously for status bars.
- `update`: install the latest release, or build it from source.
- `logs`: list, print and delete the log files.
- `paths`: show where Rhylo keeps its files.

Options choose other locations for the config file, the state file, the cache and the library (`--config`, `--state-file`, `--cache-dir`, `--library-dir`, `--base-directory`). Others start the app with temporary settings that are locked in the app and never saved (`--set`, `--renderer`, `--style`, `--preset`, `--player`, `--offset`, `--no-controls`). `--log-level`, `--log-stdout` and `--log-file` control the log of one session.

Every command, option and output format is described in **[CLI.md](CLI.md)**. `rhylo --help` and `rhylo <command> --help` list them too.

On Windows, every command except `tui` and `widget` works. Rhylo isn't added to your `PATH` there; see [CLI.md](CLI.md#on-windows).

`rhylo widget` puts the lyrics on a layer-shell surface for Wayland bars and shells; **[QML.md](QML.md)** shows how to build it into a Quickshell config. `rhylo widget --full` shows the whole fullscreen view there, with the cover, animated artwork and controls, and every part can be turned on or off by itself. `rhylo widget --ndi` streams them with transparency over the NDI protocol and shows a live overview of the stream in the terminal. The app can stream by itself too, see [NDI output](#ndi-output).

## Key bindings

Every key and the window's mouse actions are listed in **[KEYBINDINGS.md](KEYBINDINGS.md)**. In the terminal, press `?` to see them.

## How lyrics are picked

When a song starts, every enabled provider is asked at the same time. The results are judged in your priority order:

- **The best sync wins**: word sync beats line sync, which beats unsynced lyrics.
- **Ties go to the priority order**: when two providers have the same kind of sync, the one higher in the list wins.
- **Your local library comes first** when "Prioritize local library" is on (the default). A saved sync that clearly matches the song beats every provider below the library in the list, even one with a better sync. Providers above it still need a strictly better sync to win.
- **Prefer synced lyrics** (Settings → Lyrics) can be turned off to just take the first provider that has any lyrics.

Rhylo stops waiting as soon as the winner is certain, so a slow provider doesn't hold up the lyrics.

Not happy with the pick? Press `s` to see every result from every provider and choose another. Your choice is remembered for that song. The results are kept for 5 minutes, so opening the picker again is instant; "Search again" (`r`) asks every provider anew. Press `R` to fetch everything again without the cache.

## How animated covers are found

The window (not `rhylo tui`) looks for an animated cover whenever the album changes. It goes through these steps and stops at the first one that finds a cover:

1. **Saved lookups**: an album found before plays without asking Apple Music again. An album known to have no animated cover is skipped until "Remember missing covers for" runs out.
2. **Album search**: Rhylo searches Apple Music for the artist and the album, leaving out edition notes such as "(Deluxe Edition)" or "- EP". An album counts when its name matches and its album artist is one of the song's artists. Another edition of the same album counts too, so a deluxe edition can borrow the standard edition's cover, but a live album never stands in for a studio one. Exact names win over other editions.
3. **Compilations**: soundtracks and other albums credited to "Various Artists" don't list the song's artist, so Rhylo looks for the playing song itself (same title and artist) on an album of that name. It then takes an animated edition of that album credited to the same album artist. A compilation that doesn't contain the song never matches.
4. **Singles and EPs**: a single usually has no animated cover of its own. When the album is a single (named after the song, marked "Single" or "EP", or listed as a single on Apple Music), Rhylo finds the album the song also appears on and uses its animated cover, or that of another edition of it. Full albums never borrow a cover this way, so a hits compilation can't take over a song's original album.
5. **The stream**: the album gives a square and a tall video. Rhylo picks the one the layout needs, in the quality from Settings → Animated covers (the closest one at or below it, H.264 when there is one), and plays it with `ffmpeg`. With "Save to disk" it keeps a copy, so loops and later plays come from disk.

Titles are compared without notes such as "(feat. …)" or "- Remastered". The search uses Apple Music's US catalog.

Songs from the same album share a lookup, and a song that leads to the cover already playing keeps it running instead of starting over. When the cover is ready within half a second of the song change it shows right away; otherwise the still cover shows first and fades into the animated one. In the side by side layout the immersive cover uses the tall video (the square one when it is expanded and Expanded cover shape is `square`) and the stacked layout the square one; the other one waits paused in the background, so switching layouts crossfades between them during the layout animation.

### Choosing the animated artwork

Not happy with the cover Rhylo found, or did it find none? Right-click the window and pick Choose animated artwork. The entry is there while a song with an album plays and Settings → Animated covers is on. Point at a cover to see it move, and click it to use it:

- **Automatic** goes back to the steps above.
- **Still cover** turns the animated cover off for this album only.
- **Apple Music** covers for the album come first, followed by others from the same artist. Change the search to use the cover of any other album.
- **Add your own** takes a video or an animated image (GIF, WebP or APNG) from a file, a link or by dropping it on the window. Links have to lead to the file itself or to an `.m3u8` stream, not to a web page.
- **Your artwork** lists everything you added before, ready to use for any album. Click its bin twice to delete it for good; albums that used it go back to Automatic.

Your own artwork has two shapes: a square one, and a tall one that is recommended for the immersive cover. One is enough, as Rhylo crops it to fill the other shape. Each file can be up to 512 MB. Rhylo keeps its own copy, so the original can move or go offline, and clearing the cover cache doesn't touch it.

The choice is remembered for the album and shared by its editions, so picking a cover for a deluxe edition also changes the standard one.

## Lyrics providers

Reorder providers, turn them on or off, and change their options in Settings → Providers. In the window, click a provider to open its settings, flip its switch to turn it on or off, and use its up and down arrows to move it. In the terminal, Enter opens a provider's settings, Space toggles it, and `Shift+↑`/`↓` or `K`/`J` move it.

| # | Provider | Key needed | How it looks songs up |
| --- | --- | --- | --- |
| 1 | Local library | No | Your own saved syncs, matched by title, artist and length |
| 2 | [Spicy Lyrics](https://spicylyrics.org) | Optional | By Spotify ID when the player exposes one, otherwise by search |
| 3 | [lrc.red](https://lrc.red) | No | By ISRC when the player exposes one, otherwise by title and artist |
| 4 | [Better Lyrics (Unison)](https://unison.betterlyrics.org) | No | By searching title and artist |
| 5 | [lrcmux](https://lrcmux.dev) | No | By title, artist, album and length; gathers syncs from Deezer, KuGou and YouTube Music |
| 6 | [LRCLIB](https://lrclib.net) | No | By title, artist, album and length, then a search |

### Spicy Lyrics

Spicy Lyrics returns community syncs first, then Apple Music and Spotify syncs. It works out of the box with Rhylo's built-in key, which everyone shares.

**Your own key (optional):** a key of your own gets a rate limit of its own.

1. Create a secret key at [developers.spicylyrics.org](https://developers.spicylyrics.org) → Dashboard → Applications.
2. Paste it into Settings → Providers → Spicy Lyrics → API key. Entering a key turns on "Use your own key"; turn that off to go back to the built-in key. Or set the `SPICY_LYRICS_SECRET_KEY` environment variable, which takes precedence even when "Use your own key" is off.

When the player doesn't give a Spotify ID, "Auto-match" decides how loose a search match Spicy Lyrics may pick on its own: `exact`, `likely`, `version`, `other artist` or `related`. A different version of a song has different timings, so `exact` (the default) is safest.

Spicy Lyrics' search finds tracks, not lyrics, so some of its results in the sync picker (`s`) may have no lyrics at all. With **Check results** on (the default), Rhylo asks for the lyrics of the first results and only lists the ones that have them; the rest aren't listed. **Results to check** sets how many, from 1 to 20 (5 by default). Each one is a request against the key's rate limit. Turn Check results off to list every result unchecked, using a single request.

### Spicy Lyrics' human check

Spicy Lyrics now only gives its lyrics to apps that use its official SDK, and the SDK makes sure a person is using the app with a [Cloudflare Turnstile](https://www.cloudflare.com/products/turnstile/) check. This is Spicy Lyrics' requirement, not Rhylo's, and there's no way around it: their terms forbid skipping, automating or reimplementing the check, so Rhylo runs the SDK exactly as Spicy Lyrics publishes it.

**How it works:**

- As long as Spicy Lyrics still answers Rhylo directly, nothing changes. There's no check and no extra memory use.
- Once it stops answering directly, Rhylo starts a small helper in the background. The helper runs Spicy Lyrics' SDK in a built-in web view (WebKitGTK on Linux, Microsoft Edge WebView2 on Windows) and sends every Spicy Lyrics request through it.
- Most of the time you only see a check when the helper first starts. In the window, a **Quick check** dialog shows the "Verify you are human" box; click it and the lyrics load. In `rhylo tui` and `rhylo widget`, a small "Spicy Lyrics verification" window opens instead.
- A passed check lasts up to 6 hours. Songs you play in that time need no new check.

**What it costs** (measured on Linux; on Windows the idle page is closed after five seconds too, but the numbers differ):

- While a Spicy Lyrics request runs, the helper uses about 160–170 MB of memory for a few seconds.
- Five seconds after the last request, it closes its page and hands its idle memory back to the system. It then sits at about 55 MB, plus a little in zram or swap. Without a systemd user session or without zram or swap, that's about 110 MB.
- It uses no CPU while idle.
- The helper stops after **Keep check for** (6 h by default) without Spicy Lyrics requests, and right away when you turn Spicy Lyrics off or quit Rhylo.

**If it bothers you:**

- **Keep check for** (Settings → Providers → Spicy Lyrics, 15 minutes to 6 hours): lower it to free the memory sooner. The next song after it stops may ask for a new check.
- **Clear check**: forgets the passed check and deletes the helper's saved data and cookies right away.
- **Turn Spicy Lyrics off**: the helper never runs. The other providers keep finding lyrics, just without Spicy Lyrics' community syncs.
- **Use your own secret key**: an approved Spicy Lyrics *Server* app's secret key (`sl_sk_…`) keeps working without the SDK, so it never needs the check or the helper.
- **"Not now"** in the Quick check dialog closes it. That song's Spicy Lyrics request gives up after a short wait, and the other providers still answer.

### Matching other copies of a song

Most providers have a **Duration tolerance**. Lyrics for another copy of a song, such as the same track in a different player or on a different album, are used when the title and artist match and the length differs by at most this many seconds (2 s by default).

### Credits

Rhylo always shows where the lyrics came from:

- The provider and its source (for example "Spicy Lyrics · Apple Music" or "lrcmux · Deezer") appear in the track header, or under the lyrics when the header is hidden or Source in header is off.
- Community syncs credit the people who made them, with links, on one line under the lyrics.
- lrc.red, LRCLIB and Unison are credited and linked under the lyrics, as their terms ask. Follow Unison's song link to vote on, report or fix a sync.

## Local library

Click Library in the window's status bar (or press `L`) to open the library. It shows the playing song and your saved syncs as cards; click Import lyrics (or press `i`) to add one for the playing song, and click a card's bin twice to remove it.

**Sources:**

- **File**: starts in your default folder, set in Settings → Providers → Local library or during the welcome tour.
- **URL**: any `http://` or `https://` address that returns a lyrics file.
- **Clipboard**: needs `wl-paste`, `xclip` or `xsel` on Linux.

**Saved or temporary:**

- **Saved** syncs are kept in your library and used whenever the song plays again.
- **Temporary** syncs only last for the current session and the current song.

**Check for changes** (on by default for saved syncs) re-reads the original file or URL every time the sync loads, so edits show up right away. If the source is gone, the saved copy is used instead.

**Supported formats** (detected automatically):

- LRC, including enhanced LRC with word timings
- TTML (Apple Music and AMLL)
- SRT, WebVTT, ASS/SSA, SBV, SAMI
- JSON from Spotify, LRCLIB and Apple Music
- Plain text (unsynced)

Lines keep the order they have in the file. A line timed out of sequence, such as an unsynced `00:00:00.000` line at the end of a TTML file, stays where it is and is placed right after the line before it.

Library syncs are never cached; they are read from the library itself.

## Appearance

Most of the look changes live while the song plays. The window and the terminal share the settings under [Shared options](#shared-options). Each also has settings of its own, and settings that only one of them uses are hidden in the other.

### The window

In Settings → Scenery:

| Setting | What it does |
| --- | --- |
| Background | `drift` lets the album's colours drift slowly behind the lyrics, `still` is a calm gradient of the same colours, `solid` uses one colour |
| Motion | How fast the colours drift in `drift` (0 to 3×, 1× by default). The drift rests while the music is paused |
| Vibrance | How saturated the album colours are. 0 turns them grey |
| Dim | Darkens the background so the lyrics stand out |
| Glass blur | How strongly the frosted glass (settings, dialogs, menus, tooltips) blurs what is behind it |
| Window opacity | Below 1 the window turns see-through, and compositors such as Hyprland blur whatever is behind it |
| Immersive album cover | In the side by side layout the cover fills its whole side of the window and melts into the background, with the song details resting on it. `off`, `animated only` (the default, only for albums with an animated cover) or `on` |
| Expand immersive cover | While the immersive album cover shows, the window splits evenly between the cover and the lyrics instead of 40/60, giving the cover more room. `off` (the default), `animated only` (only for albums with an animated cover) or `on` |
| Immersive cover vignette | Darkens the immersive album cover towards the window edges (on by default) |

In Settings → Animated covers:

| Setting | What it does |
| --- | --- |
| Animated covers | Plays the album's motion artwork from Apple Music in place of the still cover when it has one (on by default, needs `ffmpeg`) |
| Only in immersive | Plays animated covers only where the immersive album cover can show them, in the side by side layout. The stacked layout keeps the still cover (off by default) |
| Play while paused | Keeps the animated cover moving while the song is paused. Off by default, so the cover stops with the music |
| Cover quality | Resolution of the square cover, `1080x1080` by default. The two largest only come as HEVC, which takes more processing power |
| Immersive cover quality | Resolution of the tall cover used by the immersive album cover, `1080x1440` by default |
| Expanded cover shape | Which video the expanded immersive cover plays: `square` (the default) fills the wider half better, `tall` keeps the immersive cover's usual video |

In Settings → Cache, next to the lyrics cache:

| Setting | What it does |
| --- | --- |
| Cover caching | `save to disk` (the default) streams a cover the first time and keeps a copy; `always stream` fetches it every time and writes nothing |
| Cover cache size | How much disk space saved covers may take, 1 GB by default. The ones played longest ago go first |
| Remember missing covers for | How long Rhylo remembers that an album has no animated cover before asking again, 30 days by default |
| Clear cover cache | Deletes every saved cover and lookup. The button shows how much space they take |

In Settings → Window:

| Setting | What it does |
| --- | --- |
| Layout | `auto` puts the song next to the lyrics when the window is wider than 1080 pixels, with the lyrics taking 60% of the width, and stacks them in narrower ones; `side by side` and `stacked` keep one layout |
| Song side | Which side holds the cover and song details in the side by side layout, `left` by default |
| Notification position | Where short messages appear: `top`, `bottom` (the default) or a corner. They move aside so they never cover the controls |
| Style switch | Shows a Rise / Flow switch in the status bar (off by default) |
| Background vocals button | Shows a button in the status bar that hides or shows background vocals when the song has them (off by default) |
| Volume slider | Shows a volume slider with the playback controls, under them in the side by side layout and next to the progress bar when stacked (on by default). It only appears when the player lets Rhylo change its volume, which Windows doesn't offer, so it never shows there |
| Lyrics size | Size of the lyrics in points (40 by default). The interface follows your display scale |
| Font / Font weight | Font family and weight of the lyrics and the interface. An empty font picks a clean sans-serif font that is installed |
| Depth of field | Lines further from the one being sung drift slightly out of focus |
| Animation speed | Speed of every transition: scrolling lines, words, panels and the background fade |
| Start in fullscreen | Open the window in fullscreen. `F11`, the status bar button or a double-click switch at any time |
| Hide idle pointer | In fullscreen, hide the pointer after a few seconds without moving the mouse |
| NDI output | Streams a fullscreen view of Rhylo over the network and adds the [NDI page](#ndi-output) to the settings (off by default, Linux only for now) |

#### NDI output

With Settings → Window → NDI output on, Rhylo streams a fullscreen view of itself over the NDI protocol for OBS and other receivers. It starts with the app, stops when you switch it off or quit, and keeps running while the window is minimised, covered or on another workspace.

The picture is drawn apart from the window, at its own size and frame rate. It follows the app's settings as you change them, and the song, lyrics and covers the app already has. Settings, menus, messages and the welcome tour never show up in it. While no receiver is connected it idles at about one frame a second, and one that connects gets a current picture right away.

Settings → NDI shows how the stream is doing: the receivers, the song, rendering, and how much of the computer it uses. Start, Stop and Restart are at the top. Stop only lasts until Rhylo starts again; to keep it off, turn the switch in Settings → Window off. Below are the options for the output:

| Setting | What it does |
| --- | --- |
| Source name | The name receivers list the stream under, `Rhylo` by default |
| Resolution | `1920x1080` by default. `custom` adds a width and a height |
| Frame rate | Frames sent every second while a receiver is connected, `60 fps` by default. The window's own limit doesn't apply |
| Scale | Multiplies the resolution and everything in the picture, like a display scale |
| Background | `app` sends the app's background. `transparent` leaves it out, to lay the lyrics over other sources |
| Hide when nothing plays | Fades the picture out while the music is paused or a song has no lyrics (off by default) |
| Cover, Song details, Song progress, Playback buttons, Volume, Lyrics | `app` shows the part when the app does; `on` and `off` decide it for the output only |

To stream something other than the app, such as a strip with two lines of lyrics, use [`rhylo widget --ndi`](CLI.md#ndi).

In Settings → Performance:

| Setting | What it does |
| --- | --- |
| Frame rate limit | `display` (the default) follows the screen's refresh rate. You can also pick a limit from `30 fps` to `360 fps`. One above the refresh rate draws more frames than the screen shows, so what you see is always the newest one, and uses more power. A lower one saves power |
| Limit when unfocused | A lower frame rate while another window has the focus, `no limit` by default. Fullscreen always runs at the full rate |
| Allow tearing | Shows each frame the moment it's ready, even halfway through a screen refresh (off by default). The lowest delay, but a cut line may show. Only matters when the frame rate limit is above the refresh rate |
| Draw lyrics on | `GPU` (the default) is the smoothest and leaves the processor almost idle. `CPU` draws the lyrics on the processor and only uses the graphics card to put the window together |
| Graphics card | `automatic` (the default) uses the one your screens are plugged into; `integrated` and `dedicated` pick one yourself. Takes effect the next time Rhylo starts |
| Background quality | The resolution the background colours are drawn at: `low`, `balanced` (the default) or `full` |
| Background frame rate | Redraws the drifting background less often than the lyrics to save power. `every frame` by default |
| Pause when hidden | Stops drawing and playing animated covers while the window is on another workspace or fully covered (on by default). The music is not affected |
| Performance overlay | A box in the top corner next to the song with the frame rate, a frame-time graph, build and render times, CPU and memory use and the graphics adapter. `F3` or the right-click menu toggle it |

### The terminal (`rhylo tui`)

#### Renderers

- **Cell** draws with terminal text. Depth dimming makes lines further from the current one fainter, standing in for blur. Its frame rate defaults to 60 fps.
- **Pixel** (the default) draws real fonts with blur, scaling and glow through the kitty graphics protocol. Each frame is a full image, so its frame rate defaults to a more modest 30 fps. You can pick the font family (empty means the system sans-serif), weight and size in terminal rows (2 by default).

Press `m` to switch between them. If the terminal doesn't support kitty graphics, Rhylo uses the cell renderer. The Renderer, Cover art, Syllable spacing and Pixel frame rate/font/weight/size settings are then hidden, and so is the `m` key.

#### Presets

- **Rhylo**: the default look: pixel renderer, font size 2 rows, joined syllables, a quick scroll that starts 250 ms ahead.
- **Spicy Lyrics**: matches the Spicy Lyrics extension: real fonts and depth blur in the pixel renderer, an album-coloured gradient, a slightly larger font (2.2 rows), glowing words, syllables that grow on their own and the extension's quick default scroll, with no scroll ahead. On terminals without kitty graphics, it brings the colours, glow and scroll to the cell renderer.

When your look settings no longer match either preset, the Preset setting shows "custom".

#### Terminal-only options

In Settings → Appearance (Mouse is in Settings → Scrolling):

| Setting | What it does |
| --- | --- |
| Style | `Rise` or `Flow`, also switched with `v` |
| Background | `none` (keep the terminal background), `solid` or `gradient` |
| Line gap | Blank rows between lyric lines |
| Depth dimming | Makes lines further from the current one fainter (cell renderer) |
| Syllable spacing | `joined` keeps syllables touching, `separate` scales each one on its own (pixel renderer, Rise style) |
| Frame rate / Pixel frame rate | How often each renderer draws |
| Mouse | Turn it off to keep your terminal's own text selection |

### Shared options

In Settings → Appearance:

| Setting | What it does |
| --- | --- |
| Album art theming | Colours the lyrics and background from the album cover |
| Cover art | Shows the album cover next to the lyrics (in the terminal, kitty graphics only) |
| Track header / Progress bar / Status bar | Show or hide each part of the screen |
| Source in header | Shows where the lyrics came from under the artist (on by default). Off moves it to the end of the lyrics, between the writers and the credits |
| Clean titles | Hides featured artists, such as "(feat. …)", from the song title (on by default). Lyrics are still looked up with the full title, and `rhylo now-playing` keeps reporting it |
| Alignment | `left` keeps duets on opposite sides, `center` centres every line |
| Fade sung lines | Lines fade away once they've been sung |
| Glow | Words brighten toward the accent colour as they're sung |
| Emphasis on held words | Words held for a second or more animate letter by letter |
| Merge split words in Flow | Off (the default) sweeps and lifts each syllable of a split word on its own timing in Flow; on treats the whole word as one piece |
| Contrast | Makes unsung and sung lines brighter or darker |

### Scrolling

In Settings → Scrolling:

- **Staggered scrolling**: each line follows the one above it with a short delay, rippling down the screen. When you jump back to an earlier line, the ripple runs from the bottom up instead. Off by default.
- **Smooth scrolling**: the lyrics glide to the next line and settle softly. Off by default. Turn on both for lines that glide one after another; with both off, the whole page moves over quickly, like Spicy Lyrics does by default. The Flow style always uses its own scroll, whatever these two are set to.
- **Speed**: how fast the lyrics move to the next line, for every kind of scroll. Scrolling by hand always responds at the same speed.
- **Scroll ahead**: start moving to a line slightly before it's sung.
- **Wait for background vocals**: off by default, so the lyrics move on when the next line starts, even if the previous line's background vocals are still being sung; on keeps that line in focus until they end.
- **Resume following after**: how long after you stop scrolling before the lyrics follow the song again (5 s by default).

When two lines are sung at the same time and the second one would end while the lyrics are still moving to it, they go straight to the line after it instead of scrolling twice in a row. How long that takes follows the animation and its speed, so a faster scroll skips fewer lines.

While a song plays, the lyrics only ever move forward, even when lines overlap or the sync lists them out of order. They go back when the song does, when you change the sync offset or Scroll ahead, or when they return from scrolling by hand. If your player corrects its position by a second or less, the lyrics wait for the song to catch up instead of jumping back.

### Lyrics options

In Settings → Lyrics:

- **Romanization, translation and background vocals**: turn each on or off.
- **Fix background lines**: on word-synced lyrics that have no background vocals, moves words in parentheses into a background line.
- **Interlude dots**: shows dots during instrumental breaks, with a threshold for the shortest gap that counts.
- **Reserve interlude space**: keeps an empty line for the dots at all times instead of pushing the lines below away when they appear.
- **Interludes over background vocals**: off by default, so the dots wait until background vocals have finished; on shows them while background vocals are still being sung.
- **Join split words**: merges a word's syllables into one unit for a smoother wipe.

## Timing and sync

- **Per-track offset**: if a sync runs early or late, nudge it with `[` `]` (50 ms) or `{` `}` (250 ms), and reset it with `=`. The offset is saved for that song.
- **Global offset** (Settings → Sync): shifts every song. A positive value shows lines earlier. Per-track offsets add to it.
- **Smoothing**: glides small position corrections from the player instead of jumping.
- **Snap threshold**: corrections bigger than this, such as after a seek, jump immediately.
- **Position poll interval** (Settings → Player): how often the position is re-read from the player. Between reads it is extrapolated.

## Playback controls

Settings → Controls → Playback controls (on by default) lets Rhylo play, pause, seek and skip through MPRIS or the Windows media controls. Turn it off to keep Rhylo read-only. While it's on, you can also:

- set how far `h` / `l` seek (Seek step),
- click or drag the progress bar,
- click a lyric to jump to its line, or to the exact word when the sync has word timings (Settings → Scrolling → Click to seek). In the window, the line or word under the pointer is highlighted so you see what a click will jump to: Settings → Scrolling → Hover highlight brightens it (`colored`, the default), draws a soft box around it (`box`) or turns this off.

### Choosing a player

- **Auto** (the default) follows whichever player is playing, preferring the ones in "Preferred players" (by default `spotifast, spotify`).
- **Fixed** only follows one player, named by process, MPRIS bus name or identity, such as `spotifast`. On Windows, use its process name, app ID or name, such as `spotify`.

Press `p` to pick from the players that are running right now.

## Files

| Path | What's in it |
| --- | --- |
| `~/.config/rhylo/config.json` | Settings, including your Spicy Lyrics API key if you set one |
| `~/.local/state/rhylo/state.json` | Per-track offsets, chosen syncs, the animated artwork chosen per album and the welcome tour status |
| `~/.cache/rhylo/` | Cached lyrics and lookups. `covers/` holds the saved animated covers and their lookups |
| `~/.local/share/rhylo/library/` | Your saved syncs: an `index.json` plus a copy of each file in its original format |
| `~/.local/share/rhylo/artwork/` | The animated artwork you added yourself, one folder for each |
| `~/.local/share/rhylo/spicy-webview/` | The Spicy Lyrics helper's web data (cookies, storage). Settings → Providers → Spicy Lyrics → Clear check deletes it |
| `~/.local/state/rhylo/logs/` | A log file for every launch, kept for a week by default |
| `$XDG_RUNTIME_DIR/rhylo.sock` | The socket the running app answers `rhylo` commands on |

On Windows, the installed and the portable version share these:

| Path | What's in it |
| --- | --- |
| `%APPDATA%\rhylo\config.json` | Settings |
| `%APPDATA%\rhylo\library\` | Your saved syncs |
| `%APPDATA%\rhylo\artwork\` | The animated artwork you added yourself |
| `%LOCALAPPDATA%\rhylo\state.json` | Per-track offsets, chosen syncs and the rest of the state |
| `%LOCALAPPDATA%\rhylo\spicy-webview\` | The Spicy Lyrics helper's web data |
| `%LOCALAPPDATA%\rhylo\cache\` | Cached lyrics, lookups and animated covers |
| `%LOCALAPPDATA%\rhylo\logs\` | A log file for every launch, kept for a week by default |

On the first start with these default paths, when `~/.config/rhylo/config.json` doesn't exist yet, Rhylo copies the settings, state and library of Lyrminal (its old name) from the matching `lyrminal` folders. Lyrminal's files are left as they are.

The paths follow your `XDG_*` directories when those are set. With `--base-directory <dir>` or `--temp-base-directory`, they go under that folder instead (`<dir>/.config/rhylo/config.json`, `<dir>/.local/state/rhylo/state.json` and so on), which is handy for trying a fresh install without touching your own settings. Each path can also be moved on its own; see [CLI.md](CLI.md#global-options). `rhylo paths` prints where they are.

Settings are best changed in the app or with `rhylo settings`, but the file is plain JSON. The app picks up edits to it as soon as you save them, unless you turn off Settings → About → Live reload config. Settings → About → Reset all settings restores every default, including API keys.

**Cache:** fetched lyrics are kept for 7 days by default (Settings → Cache, at most 30 because of Spicy Lyrics' terms). You can turn the cache off or clear it there.

**Logs:** every launch writes its own log file, which starts with the version and your system details. Settings → About sets how much is logged and how long logs are kept (a week by default), and has buttons to copy the current or the previous log and to clear old ones. Rhylo started from a terminal prints its log there too. [CLI.md](CLI.md#rhylo-logs) has the commands and flags.

## Troubleshooting

**Something doesn't work and you want to report it**

- Click Copy next to Settings → About → Current log, or Previous log after a crash, and paste it into the [issue](https://github.com/BajekekButLost/rhylo/issues). `rhylo logs show` prints it if Rhylo doesn't start.
- For more detail, set Settings → About → Log level to Debug first and make the problem happen again.
- API keys are left out of the log, but it does name the songs you played and your music players.

**"No player" or the wrong player is followed**

- Make sure your player is running and exposes MPRIS. On Windows, it has to show up in the media controls in the quick settings (`Win+A`).
- Press `p` to pick it, or set a fixed player in Settings → Player.

**Animated covers don't show up for music from a browser on Windows**

- Microsoft Edge doesn't tell Windows which album is playing, and Rhylo needs the album to find its animated cover. Other browsers may do the same. The player's own app usually passes it on.

**The window stays black or empty, or doesn't open**

- On Windows, install the newest driver for your graphics card.
- On Linux, make sure your graphics driver has Vulkan or OpenGL ES 3 support (for Mesa, the `vulkan-radeon`, `vulkan-intel` or `mesa` packages; for NVIDIA, its own driver).
- With more than one GPU, Rhylo draws on the one your screens are plugged into. To try another, run `rhylo settings set desktop.graphicsCard integrated` (or `dedicated`, or `automatic` to go back) and start Rhylo again. On Linux you can also pass the driver to use, e.g. `VK_LOADER_DRIVERS_SELECT='*nvidia*' rhylo`.
- On Linux, `rhylo tui` keeps working in a terminal either way.

**The pixel renderer or cover art doesn't show in `rhylo tui`**

- Your terminal needs the kitty graphics protocol (kitty, Ghostty, WezTerm).
- It doesn't work inside tmux or screen; run Rhylo directly in the terminal.

**The lyrics are early or late**

- Use `[` `]` / `{` `}` for this song, or the global offset for every song.
- A different version of a song (live, remaster, radio edit) often has different timings. Press `s` and pick a sync for the right version.

**No lyrics are found**

- Check that at least one provider is enabled in Settings → Providers.
- If Spicy Lyrics says it is rate limited, wait a minute or add your own key in Settings → Providers → Spicy Lyrics.
- Press `R` to try again without the cache, or `s` to search all providers.
- You can always add your own sync with `L`.

**The NDI output doesn't start**

- Settings → NDI says why, and Retry tries again.
- If the NDI runtime isn't installed, get `libndi.so.6` from [ndi.video](https://ndi.video) or your distribution. When it isn't on the library path, start Rhylo with `NDI_RUNTIME_DIR_V6` set to its folder. The Flatpak only sees your home folder, so the file has to be in there.
- If the source name is taken, another program on this computer streams under it, perhaps a `rhylo widget --ndi`. Close that one or pick another source name.

**The clipboard import fails on Linux**

- Install `wl-paste` (Wayland), `xclip` or `xsel`.

**Spicy Lyrics says it needs WebKitGTK or a desktop session**

- Install WebKitGTK 4.1 (`webkit2gtk-4.1` on Arch, `libwebkit2gtk-4.1-0` on Debian and Ubuntu).
- The check needs a graphical session, so it can't run over plain SSH. The other providers still work there.

**Spicy Lyrics keeps asking for the check**

- A check is kept for up to 6 hours, but only while its helper runs. Raise Settings → Providers → Spicy Lyrics → Keep check for so the helper stays around longer.
- A check that failed, or that you closed with "Not now", is asked for again on the next Spicy Lyrics request.

## Privacy

Rhylo has no account, no telemetry and no server of its own. It asks the lyrics providers for lyrics directly from your computer and checks GitHub for new releases unless you turn that off, so those services see your IP address like any website would.

Rhylo's [log files](#files) name the songs you played. They stay on your computer, and nothing sends them anywhere.

**Spicy Lyrics SDK:** Rhylo uses the Spicy Lyrics SDK. Its frame receives your IP address and technical details of your browser and connection, and passes them to Cloudflare Turnstile to check that a person is using Rhylo. Spicy Lyrics' [SDK Privacy Notice](https://developers.spicylyrics.org/privacy/sdk) explains what is collected and how to exercise your rights. Rhylo only gives the SDK the song it needs lyrics for. The SDK only runs once Spicy Lyrics requires it, and never while Spicy Lyrics is turned off.

## Credits

Rhylo's look is modelled on **[Spicy Lyrics](https://github.com/Spikerko/spicy-lyrics)** by [Spikerko](https://github.com/Spikerko). Its word and syllable animations, the springs and easing curves behind them, the scrolling, the interlude dots and the overall style all follow the Spicy Lyrics extension, adapted for the terminal and the window. The window's flowing background takes its idea from Spicy Lyrics' dynamic background, rebuilt from scratch so that it only uses the album's colours. If you like how Rhylo looks, that's thanks to their work. Go give Spicy Lyrics a star, or [support Spikerko on Ko-fi](https://ko-fi.com/spikerko).

Spicy Lyrics itself credits [Beautiful Lyrics](https://github.com/surfbryce/beautiful-lyrics) by surfbryce as its inspiration.

Thanks also to the lyrics providers, and the people who sync lyrics for them, for the lyrics themselves.

## Disclaimer

Rhylo is an unofficial app. It isn't made, endorsed or supported by any of the lyrics providers it uses, or by Spotify. It only uses the providers' public APIs. All lyrics belong to their respective owners.

## License

[MIT](LICENSE)
