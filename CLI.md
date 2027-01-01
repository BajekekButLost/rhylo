# Command line

Run `rhylo` with no command to open the lyrics window, or `rhylo tui` to show them in the terminal. The other commands change Rhylo from a shell or a script, and `rhylo <command> --help` shows the options of each one.

- [Starting the app](#starting-the-app)
- [Global options](#global-options)
- [Reading from stdin](#reading-from-stdin)
- [Setting keys](#setting-keys)
- [`rhylo paths`](#rhylo-paths)
- [`rhylo settings`](#rhylo-settings)
- [`rhylo providers`](#rhylo-providers)
- [`rhylo library`](#rhylo-library)
- [`rhylo now-playing`](#rhylo-now-playing)
- [`rhylo logs`](#rhylo-logs)
- [`rhylo update`](#rhylo-update)
- [`rhylo widget`](#rhylo-widget)
- [Talking to the running app](#talking-to-the-running-app)
- [On Windows](#on-windows)
- [The Windows installer](#the-windows-installer)

## Starting the app

```text
rhylo [global options] [temporary settings]       open the lyrics window
rhylo tui [global options] [temporary settings]   show the lyrics in this terminal
```

Both start the same app with the same settings, library and socket. The window uses its own Scenery and Window settings in place of the terminal's renderer, style, background and pixel font settings, which only matter in `rhylo tui`.

The first time Rhylo starts with its default paths and no config file of its own, it copies your Lyrminal settings, sync choices, offsets and library over from `~/.config/lyrminal`, `~/.local/state/lyrminal` and `~/.local/share/lyrminal`. Lyrminal's own files are left as they are.

### Temporary settings

These change a setting for one session only. The app shows such a setting with a 🔒 in Settings and won't let you change it. It is never written to the config file: when the app saves, the file keeps its own value, and a live reload or a `rhylo settings` command doesn't override it either.

| Option | What it does |
| --- | --- |
| `--set <KEY=VALUE>` | Set any [setting key](#setting-keys), e.g. `--set desktop.scenery=still`. Repeat it for more. `--set providers.order=lrclib,spicy-lyrics` sets the provider order. |
| `--renderer <cell\|pixel>` | Use this renderer in `rhylo tui` |
| `--style <spring\|bloom>` | Use this animation style in `rhylo tui` |
| `--preset <rhylo\|spicy-lyrics>` | Use this look preset. Every setting the preset changes is locked. Presets are made for `rhylo tui`, but the settings they share with the window, such as glow and scrolling, change there too |
| `--player <NAME>` | Only follow this player: a process name, MPRIS bus name or player identity |
| `--offset <MS>` | Use this global sync offset. Positive shows lines earlier |
| `--no-controls` | Stay read-only: no play, pause, seek or skip |

On/off settings need `on` or `off` here; `toggle` isn't accepted. A temporary Spicy Lyrics `apiKey` also locks "Use your own key", which it turns on.

Temporary settings only work when starting the app, not with a command. When the in-app updater restarts Rhylo, they are passed on to the new version.

## Global options

These work for the app and for every command, and can go before or after the command.

| Option | What it does |
| --- | --- |
| `--base-directory <DIR>` | Use `DIR` as the home folder for Rhylo's files (`DIR/.config/rhylo`, `DIR/.cache/rhylo` and so on). It is created if it doesn't exist |
| `--temp-base-directory` | The same, in a new randomly named folder in the system temp directory. Its path is printed when you quit, and it is not deleted |
| `--config <FILE>` | Read and save the settings in `FILE` instead of `config.json` |
| `--state-file <FILE>` | Keep per-track offsets, chosen syncs and the tour status in `FILE` instead of `state.json` |
| `--cache-dir <DIR>` | Keep cached lyrics and lookups in `DIR` |
| `--library-dir <DIR>` | Use `DIR` as the local library (its `index.json` and the saved syncs) |
| `--socket <FILE>` | The socket the running app listens on (see [Talking to the running app](#talking-to-the-running-app)) |
| `--log-level <LEVEL>` | How much to log in this session: `off`, `error`, `warn`, `info`, `debug` or `trace` (see [`rhylo logs`](#rhylo-logs)) |
| `--log-stdout <on\|off>` | Print the log to stdout as well. `on` by default for the window and widgets, `off` for commands. `rhylo tui` draws on the terminal, so it never prints its log |
| `--log-file <FILE>` | Write this session's log to `FILE` instead of a new file in the log folder. An older Rhylo log in `FILE` is replaced; any other file is left alone and Rhylo doesn't start |
| `-h`, `--help` | Show the help |
| `-V`, `--version` | Show the version |

A path option wins over `--base-directory` for that one path. `~` means your home folder, and relative paths start in the current folder.

## Reading from stdin

Every command that changes something can take its value from stdin instead of an argument. Leave the value out, or give `-`:

```sh
echo bloom | rhylo settings set appearance.style
pass show spicy-key | rhylo providers set spicy-lyrics apiKey
printf 'lrclib\nspicy-lyrics\n' | rhylo providers order
rhylo library list | grep Kendrick | cut -c1-8 | rhylo library remove
curl -s https://example.com/song.lrc | rhylo library add
```

A single value is read whole, without the trailing newline. Lists (setting keys, provider ids, sync ids) take one item per line.

## Setting keys

Settings are named by their place in `config.json`, such as `appearance.fontScale` or `sync.offsetMs`. Case, `-` and `_` don't matter, so `appearance.font-scale` works too. `rhylo settings list` shows every key, and `rhylo settings info <key>` explains one.

Values are checked the same way as in the settings screen:

- **On/off settings** take `on`, `off`, `true`, `false`, `yes`, `no`, `1` or `0`.
- **Choices** take the names shown by `settings list`, e.g. `cell`, `pixel` or `fixed-process`. The start of a name is enough when it's unambiguous.
- **Numbers** must be inside the setting's range. A unit after the number is allowed (`250ms`).
- **Text** is taken as typed. `player.preferred` is a comma-separated list.

The window's own settings live under `desktop`, such as `desktop.scenery`, `desktop.textSize` or `desktop.windowOpacity`, and are listed in the `scenery`, `window`, `performance` and `animated-covers` tabs. They work from the shell even while you use `rhylo tui`.

The app's [NDI output](README.md#ndi-output) lives under `ndi` (Linux only). `ndi.enabled` is listed in the `window` tab and turns it on or off in a running window right away; the rest is in the `ndi` tab. `ndi.width` and `ndi.height` only count while `ndi.resolution` is `custom`. `rhylo tui` doesn't stream.

`appearance.preset` is a key of its own that applies a look preset (`rhylo` or `spicy-lyrics`). It reads `custom` when the look matches neither.

`scroll.animation` is the old name for what `scroll.staggered` and `scroll.smooth` set now. Scripts can keep using it: `staggered` and `smooth` turn that one on and the other off, and it also takes `off` and `both`. In an existing config file, an old `"animation": "smooth"` turns Smooth scrolling on, while `"staggered"`, the old default, becomes the new default with both off.

## `rhylo paths`

```text
rhylo paths [config|state|cache|library|socket|logs]
```

Prints where Rhylo keeps its files, after any path options are applied. Give one name to print only that path, e.g. `cd "$(rhylo paths library)"`. `logs` is the folder with the [log files](#rhylo-logs).

## `rhylo settings`

Covers every setting except the lyrics providers, which have [their own commands](#rhylo-providers).

| Command | What it does |
| --- | --- |
| `settings list [TAB] [--json] [--reveal]` | Every setting grouped like the settings tabs, with its key and value. Values that differ from the default show the default too. `TAB` limits it to one tab, e.g. `appearance` |
| `settings get <KEY> [--reveal]` | Print one value |
| `settings set <KEY> [VALUE]` | Change a setting |
| `settings toggle [KEY…]` | Turn on/off settings the other way |
| `settings reset [KEY…]` | Put settings back to their defaults |
| `settings reset --all` | Reset every setting except the provider settings |
| `settings info <KEY> [--json]` | What a setting does, the values it takes, its value and its default |
| `settings path` | Print where the config file is |
| `settings edit` | Open the config file in `$VISUAL` or `$EDITOR` (or `vi`, or Notepad on Windows), then check it. The file is created with the defaults if it doesn't exist yet |

`--reveal` shows secret values such as API keys, which are masked otherwise.

```sh
rhylo settings set sync.offsetMs -120
rhylo settings toggle lyrics.translation lyrics.romanization
rhylo settings set desktop.scenery still
rhylo settings set appearance.preset spicy-lyrics
rhylo settings list window --json
```

## `rhylo providers`

Providers are named by id: `local-library`, `spicy-lyrics`, `lrc-red`, `unison`, `lrcmux` and `lrclib`. Their names (`LRCLIB`, `lrc.red`, `Better Lyrics`) and any unambiguous start (`spicy`, `local`) work too.

| Command | What it does |
| --- | --- |
| `providers list [--json]` | The providers in priority order, and whether each is on |
| `providers enable [ID…]` | Turn providers on |
| `providers disable [ID…]` | Turn providers off |
| `providers move <ID> [PLACE]` | Change one provider's priority. `PLACE` is a position (1 is tried first), `up`, `down`, `top` or `bottom` |
| `providers order [ID…]` | Set the whole order. Providers you leave out go back to their default position |
| `providers options <ID> [--json] [--reveal]` | A provider's options and their values |
| `providers get <ID> <OPTION> [--reveal]` | Print one option |
| `providers set <ID> <OPTION> [VALUE]` | Change one option |
| `providers reset [ID…]` | Put providers back to their default options, position and on/off |
| `providers reset --all` | Reset every provider setting, including the order and Prefer synced lyrics |
| `providers prefer-synced [on\|off\|toggle]` | Show or change "Prefer synced lyrics": on picks the best sync, off takes the first provider with any lyrics |

Options of each provider (case, `-` and `_` don't matter here either):

| Provider | Options |
| --- | --- |
| `local-library` | `enabled`, `prioritize`, `defaultDir`, `durationToleranceSecs` |
| `spicy-lyrics` | `enabled`, `useOwnKey`, `apiKey`, `minTier`, `checkResults`, `checkedResults`, `keepCheckHours` |
| `lrc-red`, `unison`, `lrcmux`, `lrclib` | `enabled`, `durationToleranceSecs` |

As setting keys these are `providers.<provider>.<option>`, e.g. `providers.spicyLyrics.minTier`, which is what `--set` takes.

`keepCheckHours` (0.25 to 6, default 6) is how long Spicy Lyrics' passed human check is kept after the last Spicy Lyrics request; see [Spicy Lyrics' human check](README.md#spicy-lyrics-human-check). Setting the environment variable `RHYLO_SPICY_SDK=1` makes Rhylo use the Spicy Lyrics SDK even while Spicy Lyrics still answers directly, which is handy for trying the check out.

```sh
rhylo providers move lrclib top
rhylo providers set spicy-lyrics min-tier likely
rhylo providers disable unison lrcmux
```

## `rhylo library`

Syncs are named by their id. `library list` shows the first 8 characters, and any unambiguous start of an id works.

| Command | What it does |
| --- | --- |
| `library list [-s TEXT] [--json]` | The saved syncs. `-s` only lists those whose title, artist or album contains `TEXT` |
| `library show <ID> [--json]` | Everything about a sync: song, source, format, sync type, where its saved copy is and when it was added |
| `library show <ID> --content` | Print the saved copy of the lyrics file |
| `library add [FILE\|URL\|-]` | Save a sync. Without a file or URL, the lyrics are read from stdin |
| `library update <ID>` | Change a saved sync |
| `library remove [ID…] [-y]` | Remove syncs. In a terminal it asks first, unless you pass `-y` |
| `library use [ID]` | Use a saved sync for the song the running app is playing, like Enter on its card |

### Adding a sync

By default `library add` saves the sync for the song the running app is playing. To add it for another song, or when the app isn't running, describe the song:

| Option | What it does |
| --- | --- |
| `--title <TITLE>` | The song's title. Giving it means the playing song isn't used |
| `--artist <NAME>` | An artist. Repeat it for more |
| `--album <ALBUM>` | The album |
| `--duration <LENGTH>` | The length, in seconds or as `m:ss` |
| `--isrc <ISRC>` | The ISRC |
| `--spotify-id <ID>` | The Spotify track id |
| `--format <FORMAT>` | The format instead of detecting it: `lrc`, `ttml`, `srt`, `vtt`, `ass`, `sbv`, `sami`, `json` or `text` |
| `--no-watch` | Don't re-read the file or URL every time the sync loads ("Check for changes" is on otherwise) |
| `--temporary` | Don't save it: show it in the running app for the playing song until the song changes |

The other options can also be given together with the playing song, and then replace that part of it, e.g. `--album` to fix a missing album. A sync for a song that already has one replaces it, the same as in the app.

```sh
rhylo library add ~/syncs/song.ttml
rhylo library add https://example.com/lyrics.lrc --title "Song" --artist "Artist" --duration 3:45
xclip -o | rhylo library add --temporary
```

### Changing a sync

`library update <ID>` takes the same song options as `add`, plus:

| Option | What it does |
| --- | --- |
| `--source <FILE\|URL\|->` | Take the lyrics from this file or URL from now on. `-` reads new lyrics from stdin |
| `--format <FORMAT>` | The format, or `auto` to detect it |
| `--watch <on\|off>` | Whether to re-read the file or URL every time the sync loads |
| `--refresh` | Read the file or URL again now and update the saved copy |

Changing the song (title, artist, Spotify id and so on) gives the sync a new id.

When the app is running, it is told about every change to the library and loads the playing song's lyrics again if the change affects them.

## `rhylo now-playing`

Shows what the running app is playing and where it is in the lyrics. The position is worked out when you ask, with the global and per-track offsets applied.

```text
$ rhylo now-playing
playing · Childish Gambino · III. Telegraph Ave. · 1:23/4:47 · Oakland, Oakland
```

| Option | What it does |
| --- | --- |
| `-s`, `--separator <TEXT>` | Put `TEXT` between the fields instead of ` · ` |
| `-f`, `--fields <FIELD,…>` | Print these fields, in this order |
| `--full` | Print every field: status, artist, title, album, position, length, line, lines, text, progress, word, sync and provider |
| `--raw` | Print unformatted values (seconds, progress from 0 to 1) separated by tabs |
| `--json` | Print a JSON object with every field, or only those given with `--fields` |
| `--strict` | Print nothing and exit with code 3 when nothing is playing or there are no lyrics |
| `-w`, `--watch` | Keep running and print a new line whenever the track, status, line or word changes. While the app isn't running it prints an empty line and waits for it |
| `--interval <MS>` | With `--watch`, also print every `MS` milliseconds, e.g. to keep the position up to date |

Fields:

| Field | What it is |
| --- | --- |
| `status` | `playing`, `paused`, `stopped` or `no player` |
| `player` | The player's name |
| `artist`, `title`, `album` | The song. `title` is always the player's full title, even with Clean titles on |
| `time` | Position and length together, `1:23/4:47` |
| `position`, `length` | The position and the song's length |
| `line`, `lines` | The number of the line being sung and how many lines there are. `line` is 0 before the first line |
| `text` | The line being sung. Empty during an instrumental break |
| `progress` | How far into that line the song is |
| `word` | The word being sung, for word-synced lyrics |
| `next` | The next line |
| `sync` | `word`, `line` or `unsynced` |
| `provider`, `source` | Where the lyrics came from |
| `lyrics` | `ready`, `loading`, `not found`, `no track`, `unsupported` or `no player` |

The JSON output also has `cleanedTitle` (the title without featured artists such as "(feat. …)", whether or not Clean titles is on; with `--fields` it comes along with `title`), `artists` (a list), `interlude` (true during a break), `offset` (seconds), `spotifyId` and `isrc`. Without `--strict`, an app with nothing playing prints the status with the other fields empty. When the app isn't running, `now-playing` exits with code 1.

A waybar module, for example:

```json
"custom/lyrics": {
    "exec": "rhylo now-playing --watch --fields text",
    "format": "{}"
}
```

## `rhylo logs`

Every launch of the window, `rhylo tui` and each widget writes a log file of its own, such as `2027-01-02_20-31-05_window_48213.log`: the start time, what was started and its process id. A widget is called `widget-NAME`. The file starts with the version and details about your system, followed by one line per event with the time, the level, the part of Rhylo it comes from and the message.

| Command | What it does |
| --- | --- |
| `logs list [--json]` | The saved logs, oldest first, with their size and whether that Rhylo is still running |
| `logs path [LOG] [-p]` | Print where a log file is |
| `logs show [LOG] [-p] [-f]` | Print a log. `-f`, `--follow` keeps running and prints new lines as they are written |
| `logs clear [-y]` | Delete the saved logs, except those of a running Rhylo. In a terminal it asks first, unless you pass `-y` |

`LOG` is `window`, `tui`, `widget` or `widget-NAME` for the newest log of that kind, or a file name from `logs list`. Without it, the newest log of all is used. `-p`, `--previous` takes the log of the launch before it, e.g. to look at a crash.

```sh
rhylo logs show window --follow
rhylo logs show window --previous | grep -E 'WARN|ERROR'
less "$(rhylo logs path)"
rhylo --log-level debug
rhylo widget --name bar --log-stdout off
```

`logs.level` sets how much is logged and `logs.keepDays` how long logs are kept (`1-day`, `3-days`, `1-week`, `2-weeks`, `1-month`, `3-months` or `forever`). Both are in Settings → About as well, next to buttons that copy the current and the previous log. Old logs are deleted when Rhylo starts.

| Level | What it logs |
| --- | --- |
| `error`, `warn` | Only problems (`errors-only` and `warnings` as setting values) |
| `info` | Also starting up, players, songs, which lyrics were picked, covers, updates and changed settings. The default |
| `debug` | Also every provider's answer, messages shown in the app, commands sent to the player and socket requests |
| `trace` | Everything, including more from the libraries Rhylo uses |

API keys, tokens and cookies are replaced with `[hidden]` and your home folder with `~`. Song titles, artists and player names are in the log, so have a look before you post one in public. A log that grows past 8 MB loses its oldest lines.

Other commands, such as `rhylo settings`, write no log. With `--log-level` they print what they do to stderr, which keeps their stdout clean for scripts, and with `--log-file` they write it to a file.

## `rhylo update`

Checks GitHub for a newer release and installs it the same way as the in-app updater. It asks before installing.

What it installs depends on how Rhylo was installed:

- **Install script or prebuilt binary**: downloads the new binary and installs it over the running one. The download is checked with `--version` before it replaces anything.
- **`.deb`, `.rpm` or pacman package from GitHub**: downloads the new package and installs it with `apt-get`, `dnf` (or `rpm`) or `pacman` through `sudo`, which may ask for your password.
- **Windows installer or portable zip**: downloads the new installer and lets it replace the running copy without showing a window. When Rhylo is installed for everyone, Windows asks for permission first.
- **Anything else** (Fedora COPR, Flatpak, AppImage, Nix, other package managers): installs nothing. It prints the new version, how to update that kind of install, and, where there is one, the command to run (such as `sudo dnf upgrade --refresh rhylo`) and the file to download, then exits with 1. It exits with 0 when Rhylo is up to date.

| Option | What it does |
| --- | --- |
| `-y`, `--yes` | Install without asking. Needed when stdin isn't a terminal |
| `--check` | Only check. Exits with 0 when up to date, 1 when a new release is out and 2 when the check fails |
| `--from-source` | Build the release on this machine with `cargo` instead of downloading the prebuilt binary. Needs `cargo` and `tar`. Used automatically when there's no prebuilt binary for your system. Only for copies from the install script or a prebuilt binary |
| `--version <vX.Y.Z>` | Install this release instead of the latest, even an older one |
| `--force` | Install even when that version is already installed |

Builds running from a `cargo build` `target/` folder don't update themselves. A running Rhylo keeps the old version until you restart it.

## `rhylo widget`

Shows the lyrics on a Wayland layer-shell surface, so bars and shells such as Quickshell, waybar setups or a plain compositor config can put them anywhere on screen. The lyrics look and move exactly like in the window: the same renderer draws them. On its own it shows only the lyrics; [`--full`](#fullscreen) shows everything the window does in fullscreen, and every [part](#parts) can be turned on or off by itself.

```text
rhylo widget [global options] [widget options]
```

The widget is a Rhylo of its own. It follows the player, fetches lyrics and uses your config, cache, library, chosen syncs and per-track offsets, so it works without the window open, and several widgets can run at once next to the app. It picks up sync choices and offsets the app saves, but never writes `state.json` or `config.json` itself.

Unless you add [`--interactive`](#fullscreen), it is display only: clicks go through it to whatever is underneath, and it never plays, pauses, seeks or skips, whatever `controls.enabled` says. It never takes keyboard input. It needs a compositor with `wlr-layer-shell`, such as Hyprland, Sway, KDE Plasma, niri or river; GNOME doesn't have it. With [`--ndi`](#ndi) it streams over the NDI protocol instead and needs no compositor at all. See [QML.md](QML.md) for building it into a Quickshell config.

### How the settings stack up

Later steps win:

1. Your `config.json`, reloaded live like the app does (`general.liveReload`).
2. The widget's own defaults: only the lyrics, no header, album art, progress or status bar, no background. With `--full`, everything your settings show in the window, except the status bar.
3. The flags below, `--set` and the shortcuts `--style`, `--preset`, `--player` and `--offset`.
4. Changes sent over the widget's [socket](#the-widgets-socket) with `set`, using the same names as the flags.

None of it is saved. Settings changed in the app or with `rhylo settings` reach the widget through the live reload, unless a later step sets them.

### The canvas

The surface the widget opens is a fixed canvas: it covers the largest area the lyrics may ever need and never moves, because moving a layer surface takes a round trip to the compositor and stutters. Inside it, the lyrics are drawn in a content rectangle and cut to a clip rectangle, both in the canvas's own pixels, starting at its top left corner. Without the socket both are the whole canvas, or `--clip`. Moving the content only shifts the lyrics, it doesn't lay them out again, so a shell can slide them in smoothly.

The canvas never reserves space on the screen, and it ignores the space other panels reserve, so it can sit right on top of a bar. Use `--margin` to keep a standalone widget clear of one.

### Fullscreen

| Option | What it does |
| --- | --- |
| `--full` | Show the window's whole fullscreen view: cover, animated artwork, title, progress bar, buttons, volume and lyrics over the scenery |
| `--interactive [all\|parts\|off]` | Let the mouse control playback. `all`, or just the flag, takes every click and scroll on the widget. `parts` only takes them on the buttons, the bars, the lyrics and links, and lets the rest through. Default `off` |

`--full` is a set of defaults, so any other flag still wins: it covers the monitor (`--anchor all --size 0x0 --margin 0`) on the `overlay` layer, above bars and fullscreen windows, with `--background scenery`, and sets every [part](#parts), `--focus` and `--padding` to `auto`. Use `--layer background` to turn it into a live wallpaper. The layout follows your settings, e.g. `--set desktop.layout=stacked`, `--set desktop.songSide=right` or `--set desktop.immersiveCover=off`.

A `--full` widget has no close button and doesn't react to `Esc`. End it by stopping the process, or fade it out with the socket's [`hide`](#show-and-hide), e.g. from a key binding.

With `--interactive` you can press the buttons, drag the progress bar and the volume slider, click a lyric to jump to it, scroll the lyrics, and scroll over the volume to change it. It follows your settings for controls (`controls.enabled`) and clicking lyrics (`scroll.clickSeek`). With `--full --interactive all` the pointer hides when it rests, like in the window (`desktop.hideCursor`). A widget that is hidden, also by `--hide-when-idle`, takes no clicks.

### Parts

Each takes `on`, `off` or `auto`. Just the flag means `on`, and `auto` follows the window's setting.

| Option | What it shows | Default | `auto` follows |
| --- | --- | --- | --- |
| `--cover` | The album cover | `off` | `appearance.showHeader`, `appearance.albumArt` |
| `--animated-cover` | The cover's animated artwork, when there is one. Needs the cover and `ffmpeg` | `auto` | `desktop.animatedCovers.enabled` |
| `--title` | The song's title and artists | `off` | `appearance.showHeader` |
| `--source` | Where the lyrics come from, next to the title. `off` moves it under the lyrics | `auto` | `appearance.sourceInHeader` |
| `--progress` | The progress bar and the times | `off` | `appearance.showProgress` |
| `--buttons` | Previous, play and next | `off` | always on |
| `--modes` | Shuffle and repeat, when the player has them. Only in the side by side layout, like in the window | `auto` | `--buttons` |
| `--volume` | The volume slider, when the player has a volume and the widget is at least 420 pixels wide | `off` | `desktop.showVolume` |
| `--lyrics` | The lyrics. `off` leaves a now playing card | `on` | always on |
| `--messages` | Messages such as "Looking for lyrics" or "Nothing is playing" | `off` | always on |

With `--full` they are all `auto`. The parts work without it too, at any size: a widget lower than 480 pixels puts the cover on the left and everything else next to it, a taller one uses the window's stacked or side by side layout.

### Placement

| Option | What it does |
| --- | --- |
| `--name <NAME>` | Name this widget so several can run at once. It picks the socket (`$XDG_RUNTIME_DIR/rhylo/widget-NAME.sock`) and the layer namespace (`rhylo-widget-NAME`). Letters, digits, dots, dashes and underscores. Default `default` |
| `--output <OUTPUT>` | Show the widget on this monitor, e.g. `DP-1`. It waits for the monitor and comes back when it is plugged in again. Default: the compositor picks, `any` |
| `--layer <background\|bottom\|top\|overlay>` | Layer-shell layer to sit on: `background` and `bottom` stay under windows, `top` and `overlay` above them. Default `top` |
| `--anchor <EDGES>` | Screen edges to stick to, comma separated from `top`, `bottom`, `left`, `right`, or `all` or `none` for the middle. Default `bottom` |
| `--margin <PX>` | Gap to the anchored edges in pixels: `ALL`, `VERTICAL,HORIZONTAL` or `TOP,RIGHT,BOTTOM,LEFT`. Default `0,0,48,0` |
| `--size <WxH>` | Size of the canvas in pixels, e.g. `900x200`. `0` stretches it between two opposite anchors, so a width of 0 needs `--anchor left,right` and a height of 0 needs `top,bottom`. Default `900x200` |

### Layout

| Option | What it does |
| --- | --- |
| `--lines <N>` | Show at most this many lines around the current one. `1` makes a single-line karaoke strip, `0` fills the content rectangle. Default `0` |
| `--focus <0..1>` | Where the current line sits, from 0 (top) to 1 (bottom). `auto` is the window's spot. Default `0.5`, or `auto` with `--full` |
| `--align <left\|center\|right>` | Line up the lyrics on this side. `auto` follows the app's alignment, the default |
| `--padding <PX>` | Space between the content rectangle's edges and the lyrics in pixels. `auto` is the window's margin. Default `16`, or `auto` with `--full` |
| `--inner-fade <EDGES>` | Soft gradient on these edges of the lyrics area, the same one the window draws, so lines don't appear out of nowhere: `top`, `bottom`, `top,bottom`, `all` (the same as `top,bottom`) or `none`. Default `top,bottom` |
| `--inner-fade-size <PX>` | How far the inner fade reaches in pixels. `auto`, the default, matches the window: 14% of the lyrics area's height, at most 110. With `--lines` it is half the gap between lines, so only the lines scrolling in and out fade and the ones in the window stay solid |

The inner fade starts at the edges of the lyrics area, inside `--padding`, and moves with the text. `--fade-edges` is something else: it feathers the clip rectangle, so it also fades the background and works on the left and right.

### Font

| Option | What it does |
| --- | --- |
| `--font <FAMILY>` | Font family for the lyrics. Default: the window's lyrics font (`desktop.fontFamily`) |
| `--font-weight <WEIGHT>` | Font weight, 100 to 900 or `thin`, `light`, `regular`, `medium`, `semibold`, `bold`, `extrabold`, `black`. Default: the window's (`desktop.fontWeight`) |
| `--font-size <PX>` | Font size in pixels, 6 to 400. Unlike the window's text size it is an exact size. Default: `desktop.textSize` |
| `--line-height <MULTIPLE>` | Line height as a multiple of the font size, 0.6 to 4. The space between lines grows with it. Default: the style's own |
| `--letter-spacing <EM>` | Extra space between letters in em, -0.2 to 1. Default `0` |
| `--italic` | Slant the lyrics |

`auto` puts the font options back to their defaults over the socket.

### Colour

| Option | What it does |
| --- | --- |
| `--color <album\|theme\|#HEX>` | Lyrics colour: `album` takes it from the cover, `theme` is the window's text colour, or give `#rgb` or `#rrggbb`. Default `theme` |
| `--highlight-color <album\|theme\|#HEX>` | Colour of the words being sung. When a line ends it fades straight to the lyrics colour at its resting opacity. Default: the lyrics colour (`auto`) |
| `--inactive-opacity <0..1>` | Multiply the opacity of everything that isn't being sung. Default `1` |
| `--shadow <0..1>` | Soft dark shadow under the text so it stays readable over busy wallpapers, 0 for none. Default `0` |
| `--outline <PX>` | Dark outline this many pixels wide around the text, 0 to 6, 0 for none. Default `0` |

With glow on (`--set appearance.glow=on`), the glow takes the highlight colour, or the lyrics colour when only `--color` is set. With neither, it glows like the window: the lyrics colour in Flow, the theme's accent in Rise.

### Background

| Option | What it does |
| --- | --- |
| `--background <none\|solid\|scenery>` | What is drawn behind the lyrics: nothing, a solid colour, or the window's scenery in the album's colours (`desktop.scenery` picks drift, still or solid). Default `none` |
| `--background-color <#HEX>` | Colour of the solid background, `#rgb`, `#rrggbb` or `#rrggbbaa`. Default `#0f0f14b8` |
| `--opacity <0..1>` | Opacity of the background; the lyrics stay fully visible. Default `1` |

The background fills the clip rectangle, so `--clip-radius` rounds it too.

### Idle

| Option | What it does |
| --- | --- |
| `--hide-when-idle` | Fade the widget out while playback is paused or there are no lyrics. It draws nothing while hidden |
| `--idle-text <TEXT>` | Show this text when there are no lyrics, e.g. `♪`. Default: nothing |

### Clip

| Option | What it does |
| --- | --- |
| `--clip <X,Y,W,H>` | Only draw inside this rectangle of the canvas, in pixels. The socket's `geometry` command changes it live. `none` is the whole canvas, the default |
| `--clip-radius <PX>` | Round the clip rectangle's corners by this radius in pixels. Default `0` |
| `--fade-edges <EDGES>` | Feather these edges of the clip so lines fade out as they scroll away, comma separated from `top`, `bottom`, `left`, `right`, or `all` or `none`. Default `none` |
| `--fade-size <PX>` | How far the feathered edges reach in pixels. Default `24` |

These are for setups without a shell talking to the socket. To soften only where the lyrics start and end, use [`--inner-fade`](#layout) instead.

### NDI

| Option | What it does |
| --- | --- |
| `--ndi [SOURCE]` | Stream the widget as an NDI source instead of showing it on screen. Receivers list it as `HOST (SOURCE)`. Without a name it is `Rhylo`, or `Rhylo NAME` with `--name` |
| `--ndi-fps <FPS>` | Frames per second sent while a song plays, 1 to 240. Default `60` |
| `--ndi-scale <MULTIPLE>` | Stream at this multiple of `--size`, 0.25 to 4, like a display scale: `2` sends a 900x200 widget as 1800x400 with everything twice as big. Default `1` |
| `--ndi-overview <on\|off>` | Show a [live overview](#the-overview-in-the-terminal) of the stream when the widget is started in a terminal. Default `on` |

The app can stream by itself too, without a widget: turn on Settings → Window → NDI output, or run `rhylo settings set ndi.enabled on`. That stream follows the running app, and its options are the `ndi.*` [setting keys](#setting-keys). A widget and the app need different source names to run side by side.

The stream has a real alpha channel, so with `--background none` receivers that keep alpha can lay the lyrics over their own picture. Rendering happens off screen on the GPU, so it runs without a Wayland session or a compositor, but it still needs the D-Bus session bus to see the players.

It needs the NDI runtime, `libndi.so.6` (NDI 5 works too), which Rhylo loads when the widget starts. Install it from [ndi.video](https://ndi.video) or your distribution, e.g. `ndi-sdk` on the AUR. When it isn't on the library path, point `NDI_RUNTIME_DIR_V6` at its folder.

`--size` needs a fixed width and height (1920x1080 with `--full`, unless you give one), and `--output`, `--layer`, `--anchor` and `--margin` are ignored. `ndi` can't change while the widget runs, but `size`, `ndi-fps`, `ndi-scale` and `ndi-overview` can, over the socket.

While no receiver is connected, the source idles: it draws one frame a second while a song plays, plus one whenever something changes or the lyrics move on, and animated artwork stops playing, so it costs next to nothing. A receiver that connects gets a current picture right away, and the stream runs at `--ndi-fps` from then on. While the song is paused or nothing plays, a connected receiver gets at least one frame a second. The source goes back to idling 5 seconds after the last receiver left, so one that reconnects finds it still running.

#### The overview in the terminal

Started in a terminal, an NDI widget fills it with a live overview: the song with its progress, the current and the next lyric line, where the lyrics come from, and these numbers:

| Row | What it says |
| --- | --- |
| Speed | The frame rate that really goes out, next to the one it aims for, or that the stream is idle or nothing moves |
| Frame | How long a frame takes from the start of drawing until NDI has it: the average of the last two seconds and the longest so far |
| Missed | Late frames took longer than one frame's time to reach NDI. Dropped frames never went out. Frames left out on purpose, while the stream idles or nothing moves, don't count |
| Size, GPU | The resolution sent and the graphics card that draws it |
| Receivers | How many receivers are connected, and their addresses. NDI only tells a sender the number; the addresses come from Rhylo's own network connections, so only the number shows where those can't be read |
| Tally | Whether a receiver, such as a video mixer, has the stream on program or preview |
| Runtime, Format, Sent | The version of the NDI runtime, the pixel format and the number of frames sent |
| System | The share of the whole machine's processor, memory and graphics card used by Rhylo and by everything together. Graphics use needs an AMD or NVIDIA card; Intel cards only report Rhylo's own. What the driver doesn't report is left out or shown as not reported |

`q` or `Ctrl+C` stops the widget, and `r` sets the longest frame, the late, dropped and sent frames back to zero. Small terminals show the most important rows, and terminals with 256 or 16 colours or with `NO_COLOR` set get a simpler look. Messages that Rhylo or a driver would print meanwhile appear once the overview closes.

The overview never shows when the output goes to a pipe or a file, in a service, or for a job started with `&`. `--ndi-overview off` keeps it away in a terminal too.

### Settings for this widget

| Option | What it does |
| --- | --- |
| `--set <KEY=VALUE>` | Change any [setting key](#setting-keys) just for this widget, e.g. `--set appearance.style=flow`. Repeat it for more |
| `--style <rise\|flow>` | Use this animation style |
| `--preset <rhylo\|spicy-lyrics>` | Use this look preset |
| `--player <NAME>` | Only follow this player: a process name, MPRIS bus name or player identity |
| `--offset <MS>` | Use this global sync offset in milliseconds. Positive shows lines earlier |

The [global options](#global-options) work too. With `--base-directory` the socket moves to the state folder like the app's.

```sh
rhylo widget --anchor top,left,right --size 0x48 --lines 1 --align center --font-size 20 --shadow 0.6
rhylo widget --name desk --layer bottom --anchor none --size 1000x420 --style flow --background scenery --clip-radius 24 --fade-edges top,bottom --fade-size 60
rhylo widget --name side --anchor right --size 520x700 --inner-fade top --inner-fade-size 80 --color "#ffffff" --highlight-color album
rhylo widget --name stream --ndi "Stream lyrics" --size 1280x240 --lines 2 --font-size 44 --shadow 0.8
rhylo widget --name full --full --interactive
rhylo widget --name wallpaper --full --layer background --buttons off --volume off
rhylo widget --name card --cover --title --progress --buttons --lyrics off --size 520x130 --background scenery --clip-radius 20 --interactive parts
```

### The widget's socket

Each widget listens on `$XDG_RUNTIME_DIR/rhylo/widget-NAME.sock` (in the state folder with a base directory). It speaks the same JSON lines as the app's socket: send one JSON object per line and read one answer per line, `{"ok": true, …}` or `{"ok": false, "error": "…"}`. Nothing sent here is saved.

```sh
echo '{"cmd": "set", "key": "font-size", "value": 28}' | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/rhylo/widget-default.sock
```

#### `geometry`

Moves the content and clip rectangles inside the canvas. Every field is optional; the ones left out keep their value, and `null` puts `content`, `clip` or `radius` back to the default.

```json
{"cmd": "geometry", "content": [24, 8, 600, 180], "clip": [24, 8, 600, 140], "radius": 18, "opacity": 0.9, "visible": true}
```

| Field | What it is |
| --- | --- |
| `content` | Where the lyrics are laid out: `[x, y, width, height]` or `{"x", "y", "width", "height"}`, in the canvas's pixels |
| `clip` | Where they may show, the same way. Overrides `--clip` |
| `radius` | Corner radius of the clip. Overrides `--clip-radius` |
| `opacity` | Opacity of the whole widget, 0 to 1 |
| `visible` | `false` fades the widget out and `true` back in, like `hide` and `show` |

Answer: `{"ok": true}`. A shell can send this every frame while something animates; only changed values cost a redraw.

#### `set`

Changes options or settings. Use a widget option's name without the dashes, a [setting key](#setting-keys), or `style`, `preset`, `player` or `offset`. Values are text, numbers or `true`/`false`, checked the same way as the flags. Either one at a time:

```json
{"cmd": "set", "key": "highlight-color", "value": "#ffd479"}
```

or several, all or nothing:

```json
{"cmd": "set", "values": {"lines": 3, "italic": true, "appearance.style": "flow", "anchor": "top,right", "size": "460x320"}}
```

Answer: `{"ok": true, "options": {…}}` with every widget option as its flag value. Changing `output` or `layer` opens the canvas again; `anchor`, `margin` and `size` move it. `full` switches between the fullscreen view and the plain widget and keeps every option you set yourself. `name` can't change while the widget runs, and `controls.*` is refused; set `interactive` instead.

#### `show` and `hide`

```json
{"cmd": "hide"}
```

Fades the widget out or back in. A hidden widget draws nothing. Answer: `{"ok": true}`.

#### `state`

```json
{"cmd": "state"}
```

Answers with the widget's state and what it is playing:

```json
{"ok": true, "name": "default", "socket": "/run/user/1000/rhylo/widget-default.sock", "mapped": true, "output": "DP-1", "size": [900, 200], "scale": 1.25, "visible": true, "shown": 1.0, "idle": false, "playing": true, "lyrics": "ready", "geometry": {"content": null, "clip": null, "radius": null, "opacity": 1.0}, "options": {"lines": "0", "font-size": "auto", …}, "track": {…}}
```

With `--ndi`, `output` is `null`, `scale` is `--ndi-scale` and an `ndi` object adds the `source` name, the `mode` (`idle` or `active`), the number of `connections`, the `resolution` sent, the `fps` set with `--ndi-fps`, the `target-fps` of the current mode, the `measured-fps` really sent and the graphics `adapter`. `lyrics` is `ready`, `loading`, `not-found`, `no-track`, `no-player` or `unsupported`; `idle` is true while paused or without lyrics; `shown` is how far the show/hide fade is; `track` has the same fields as [`now-playing --json`](#rhylo-now-playing).

#### App commands

`now-playing`, `reload-config` and `library-changed` work as on the [app's socket](#talking-to-the-running-app), e.g. `{"cmd": "now-playing"}`.

## Talking to the running app

While the app runs, it listens on a socket. By default this is `$XDG_RUNTIME_DIR/rhylo.sock`, or `rhylo.sock` in the state folder when there's no runtime folder or a base directory is in use. `now-playing`, `library use` and `library add --temporary` ask the app through it. After `settings`, `providers` and `library` commands, the app is told to reload, so changes show up right away. On Windows it's a named pipe instead of a file; `rhylo paths socket` prints its name. Use `--socket`, or the same `--base-directory`, to talk to an app started with another one.

When a second Rhylo starts while one is running, the first keeps the socket. A leftover socket from an app that crashed is replaced, but anything else at that path, such as a regular file, is left alone, and the app then doesn't listen at all.

The app also reloads `config.json` on its own when the file changes, for example after you save it in an editor. Turn that off in Settings → About → Live reload config (`general.liveReload`). A file with a mistake is ignored, and the app keeps its current settings until you fix it.

## On Windows

Every command works on Windows except `rhylo tui` and `rhylo widget`, which say they aren't supported there yet and exit with 1.

The installer doesn't add Rhylo to your `PATH`, so give the whole path to `rhylo.exe`. In PowerShell:

```powershell
$rhylo = "$env:LOCALAPPDATA\Programs\Rhylo\rhylo.exe"
& $rhylo settings set desktop.scenery still
& $rhylo now-playing | Out-String
```

That is where Rhylo goes when it's installed just for you. For everyone it is `$env:ProgramFiles\Rhylo`.

Rhylo is a window app, so PowerShell and the Command Prompt don't wait for it: the prompt can come back before the output does. Piping the output makes them wait: `| Out-String` in PowerShell, as in the last line above, or `| more` in the Command Prompt. For the same reason the window only prints its log in the terminal when it is started with an option, such as `--log-stdout on`.

## The Windows installer

`rhylo-vX.Y.Z-x86_64-windows-setup.exe` can install Rhylo without showing its window, for scripts:

| Option | What it does |
| --- | --- |
| `-s`, `--silent` | Install without showing the installer. Installing for everyone still shows the Windows permission prompt, unless it's started as administrator |
| `--scope <user\|machine>` | Install just for you (`user`) or for everyone on this PC (`machine`). Default: the same as the copy that is already installed, or `user` |
| `--dir <DIR>` | Install into this folder |
| `--no-desktop-shortcut` | Don't add a desktop shortcut |

Without `--silent`, the other options are what the installer starts out with.

An installed copy removes itself with `rhylo.exe uninstall`, which is also what Windows Settings runs. It takes `--silent`, and `--delete-data` to delete the settings, library and cache as well.

Both exit with 0 when they worked, 1 when they failed and 2 when the permission prompt was dismissed. `uninstall` hands over to a temporary copy of itself and returns before the files are gone, so its exit code only says that it started.

```powershell
Start-Process .\rhylo-vX.Y.Z-x86_64-windows-setup.exe -ArgumentList '--silent', '--scope', 'user' -Wait
```
