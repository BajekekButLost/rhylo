# Rhylo key bindings

The terminal (`rhylo tui`) is driven by the keyboard: press `?` there for this list. The window (`rhylo`) is made for the mouse, with every feature behind a button, and it keeps a handful of shortcuts on top. Keys that only work in one of them say so.

## Window

| Shortcut | Action |
| --- | --- |
| `Ctrl+,` / `F2` | Open or close settings |
| `Ctrl+F` | Search the settings, or Apple Music in Choose animated artwork, while they are open |
| `Esc` | Close the open menu or dialog, or go back a step (a settings search is cleared first); otherwise open settings |
| `F11` | Fullscreen |
| `F3` | Show or hide the performance overlay |
| `Ctrl+Q` / `Ctrl+W` / `q` | Quit (`Ctrl+W` does nothing while you type in a text field) |
| Mouse back button | Same as `Esc` |

### Text fields

| Shortcut | Action |
| --- | --- |
| `←` `→` / `Home` `End` | Move the cursor; hold `Shift` to select |
| `Ctrl+←` `Ctrl+→` | Jump a word; hold `Shift` to select |
| `Ctrl+A` | Select everything |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy, cut and paste |
| `Backspace` / `Delete` | Delete a character or the selection; with `Ctrl`, a word |
| `Ctrl+U` | Delete everything before the cursor |
| `Tab` | Complete a folder or file path |
| `Enter` / `Esc` | Save / cancel |
| Click, drag, double-click, triple-click | Place the cursor, select, select a word, select everything |

In the settings search, `↑` and `↓` move through the results, `Enter` opens the marked one, `Tab` leaves the search bar and keeps the results, and `Esc` clears the search.

In Choose animated artwork, the arrow keys move between the covers and play the marked one, `Enter` uses it, `/` goes to the search, `i` adds your own and `d` deletes one of yours (press `Enter` to confirm). Pasting a link or the path of a file adds it as your own.

Most of the letter keys below work in the window too. The keys that only move a cursor or scroll in the terminal (`j` `k` `g` `G`, the arrow keys up and down, `PgUp` `PgDn`, `Home` `End`, `Enter`, `?` and `F1`) don't.

### Mouse

| Mouse | Action |
| --- | --- |
| Wheel or touchpad | Scroll the lyrics, or the list under the pointer |
| Click a lyric | Jump to that line or word (Settings → Scrolling); the line or word under the pointer brightens or gets a box (Settings → Scrolling → Hover highlight) |
| Click or drag the progress bar | Seek, or scrub along it |
| Double-click the background | Fullscreen |
| Right-click | Menu: choose a sync, the local library, a player or the album's animated artwork, shift the timing by 50 or 250 ms, reset it, fetch the lyrics again, lyric style and display switches, follow the song, copy the lyric line or the song title, fullscreen, the performance overlay, settings and quit |
| Drop a file | Import a lyrics file into the library. While Choose animated artwork is open, add a video or GIF (or a link to one) as your own artwork |
| Click outside a dialog | Close it (the rest of the window is blurred and can't be clicked while a dialog is open) |

The status bar along the bottom has the Rhylo logo, the player, switches for translation and romanization (when the lyrics have them), Syncs, Library, Settings and a fullscreen button. A Rise / Flow switch and a background-vocals button can be turned on in Settings → Window. The status bar is hidden in fullscreen; `F11`, a double-click or the fullscreen button, which fades in at the bottom-right corner as the pointer gets close, leaves it. The previous, play/pause and next buttons sit under the progress bar; in the side by side layout, shuffle and repeat sit at either end of that row when the player supports them (repeat cycles off, all and this song). The button next to the close button in Settings snaps settings to the right side (to the bottom on windows narrower than 1080 px), so the lyrics stay visible next to it while you change things; the status bar and the player controls slide out of the way until settings close.

## General

| Key | Action |
| --- | --- |
| `?` / `F1` | Show or hide the help (terminal only) |
| `Esc` / `F2` | Settings, or close a dialog |
| `p` | Choose the player to follow |
| `s` | Search all providers and pick another sync (results are reused for 5 minutes; `r` in the picker searches again) |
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
| `-` `+` | Volume down / up by 5%, when the player exposes its volume |
| `M` | Mute / unmute |
| `Enter` | While scrolling, jump to the line under the cursor (terminal only) |
| Click the progress bar | Seek; drag along it to scrub |
| Click the volume slider | Set the volume; drag along it or scroll over it to adjust, click its speaker icon to mute (desktop only) |
| Click a lyric | Jump to that line or word |

## NDI overview

`rhylo widget --ndi` shows a [live overview](CLI.md#the-overview-in-the-terminal) in the terminal it was started in.

| Key | Action |
| --- | --- |
| `q` / `Ctrl+C` | Stop the widget |
| `r` | Reset the counters: longest frame, late, dropped and sent frames |

## Mouse in the terminal

The mouse wheel scrolls, a click selects, and a second click opens. Clicking outside a dialog closes it. Turn off Settings → Scrolling → Mouse if you'd rather keep your terminal's own text selection.
