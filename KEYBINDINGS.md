# Rhylo key bindings

Press `?` in the app for this list. The keys are the same in the window (`rhylo`) and in the terminal (`rhylo tui`), except where a key says which one it belongs to.

## General

| Key | Action |
| --- | --- |
| `?` / `F1` | Show or hide the help |
| `Esc` / `F2` | Settings (or close a dialog) |
| `p` | Choose the player to follow |
| `s` | Search all providers and pick another sync |
| `L` / `F3` | Local library: add your own lyrics from a file, URL or the clipboard |
| `R` / `F5` | Fetch the lyrics again, skipping the cache |
| `U` | Updates: check for, install and restart into a new version |
| `Tab` / `Shift+Tab` | In dialogs: jump to the next / previous category |
| `q` / `Ctrl+C` | Quit |

## View

| Key | Action |
| --- | --- |
| `t` | Toggle translation |
| `r` | Toggle romanization |
| `b` | Toggle background vocals |
| `i` | Toggle the track header |
| `F11` | Fullscreen (window only) |
| `v` | Switch style (Spring / Bloom) (terminal only) |
| `m` | Switch renderer (cell / pixel) (terminal only, and only in terminals with kitty graphics; elsewhere it is hidden from the help and does nothing) |

## Scrolling

| Key | Action |
| --- | --- |
| `j` `k` / `↓` `↑` | Scroll by a line (pauses auto-follow) |
| `PgDn` `PgUp` / `Ctrl+D` `Ctrl+U` | Scroll by half a screen |
| `g` `G` / `Home` `End` | Jump to the top / bottom |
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
| `Enter` | While scrolling, jump to the line under the cursor |
| Click the progress bar | Seek; drag along it to scrub |
| Click a lyric | Jump to that line or word |

In the window, the previous, play/pause and next buttons under the progress bar do the same.

## Window only

| Key | Action |
| --- | --- |
| `Ctrl+V` | Paste into the field you are editing |
| Drop a file | Import a lyrics file into the library |
| Mouse back button | Same as `Esc` |

The links in the bottom right corner (syncs, library, settings, keys) open the same dialogs as `s`, `L`, `Esc` and `?`.

## Mouse

The mouse wheel scrolls, a click selects, and a second click opens. Clicking outside a dialog closes it. In the terminal, turn off Settings → Scrolling → Mouse if you'd rather keep your terminal's own text selection.
