# Rhylo key bindings

The terminal (`rhylo tui`) is driven by the keyboard: press `?` there for this list. The window (`rhylo`) is made for the mouse, with every feature behind a button, and it keeps a handful of shortcuts on top. Keys that only work in one of them say so.

## Window

| Shortcut | Action |
| --- | --- |
| `Ctrl+,` / `F2` | Open or close settings |
| `Esc` | Close the open menu or dialog, or go back a step; otherwise leave fullscreen |
| `F11` | Fullscreen |
| `Ctrl+Q` / `Ctrl+W` / `q` | Quit (`Ctrl+W` does nothing while you type in a text field) |
| `Ctrl+V` | Paste into the field you are editing |
| Mouse back button | Same as `Esc` |

Most of the letter keys below work in the window too. The keys that only move a cursor or scroll in the terminal (`j` `k` `g` `G`, the arrow keys up and down, `PgUp` `PgDn`, `Home` `End`, `Enter`, `?` and `F1`) don't.

### Mouse

| Mouse | Action |
| --- | --- |
| Wheel or touchpad | Scroll the lyrics, or the list under the pointer |
| Click a lyric | Jump to that line or word (Settings → Scrolling) |
| Click or drag the progress bar | Seek, or scrub along it |
| Double-click the background | Fullscreen |
| Right-click | Menu: choose a sync, the local library or a player, shift the timing by 50 or 250 ms, reset it, fetch the lyrics again, lyric style and display switches, follow the song, copy the lyric line or the song title, fullscreen, settings and quit |
| Drop a file | Import a lyrics file into the library |
| Click outside a dialog | Close it |

The status bar along the bottom has the player, switches for translation and romanization (when the lyrics have them), Syncs, Library, Settings and a fullscreen button. A Rise / Flow switch and a background-vocals button can be turned on in Settings → Window. The status bar is hidden in fullscreen; `F11` or `Esc` leaves it. The previous, play/pause and next buttons sit under the progress bar.

## General

| Key | Action |
| --- | --- |
| `?` / `F1` | Show or hide the help (terminal only) |
| `Esc` / `F2` | Settings, or close a dialog (in the window `Esc` only closes; see above) |
| `p` | Choose the player to follow |
| `s` | Search all providers and pick another sync |
| `L` / `F3` | Local library: add your own lyrics from a file, URL or the clipboard |
| `R` / `F5` | Fetch the lyrics again, skipping the cache |
| `U` | Updates: check for, install and restart into a new version |
| `Tab` / `Shift+Tab` | In dialogs: jump to the next / previous category |
| `q` / `Ctrl+C` | Quit (`Ctrl+C` in the terminal only) |

## View

| Key | Action |
| --- | --- |
| `t` | Toggle translation |
| `r` | Toggle romanization |
| `b` | Toggle background vocals |
| `i` | Toggle the track header |
| `v` | Switch style (Rise / Flow) |
| `F11` | Fullscreen (window only) |
| `m` | Switch renderer (cell / pixel) (terminal only, and only in terminals with kitty graphics; elsewhere it is hidden from the help and does nothing) |

## Scrolling

| Key | Action |
| --- | --- |
| `j` `k` / `↓` `↑` | Scroll by a line, pausing auto-follow (terminal only) |
| `PgDn` `PgUp` / `Ctrl+D` `Ctrl+U` | Scroll by half a screen (terminal only) |
| `g` `G` / `Home` `End` | Jump to the top / bottom (terminal only) |
| `f` | Follow the song again |

## Timing

| Key | Action |
| --- | --- |
| `[` `]` | Shift this track's lyrics by ∓50 ms |
| `{` `}` | Shift this track's lyrics by ∓250 ms |
| `=` | Reset this track's offset |

## Playback

These need Settings → Controls → Playback controls, which is on by default. Turn it off to keep Rhylo read-only.

| Key | Action |
| --- | --- |
| `Space` | Play / pause |
| `h` `l` / `←` `→` | Seek backward / forward |
| `n` `N` | Next / previous track |
| `Enter` | While scrolling, jump to the line under the cursor (terminal only) |
| Click the progress bar | Seek; drag along it to scrub |
| Click a lyric | Jump to that line or word |

## Mouse in the terminal

The mouse wheel scrolls, a click selects, and a second click opens. Clicking outside a dialog closes it. Turn off Settings → Scrolling → Mouse if you'd rather keep your terminal's own text selection.
