# Rhylo in your own shell

`rhylo widget` draws Rhylo's lyrics on a Wayland layer-shell surface, with the same look and animation as the window, so you can put them in a bar, a popup or on the desktop of a shell you built yourself. This guide is about [Quickshell](https://quickshell.org): the repo ships a QML component, `RhyloLyrics`, that behaves like any other item in your layout and drives the widget for you. Every flag and socket command is listed in [CLI.md](CLI.md#rhylo-widget).

- [How it works](#how-it-works)
- [Installing the component](#installing-the-component)
- [A minimal config](#a-minimal-config)
- [`RhyloLyrics` reference](#rhylolyrics-reference)
- [The bar and popup example](#the-bar-and-popup-example)
- [Clipping and rounded corners](#clipping-and-rounded-corners)
- [Faded edges](#faded-edges)
- [Several widgets](#several-widgets)
- [Blur with Hyprland layer rules](#blur-with-hyprland-layer-rules)
- [Driving the socket yourself](#driving-the-socket-yourself)
- [Troubleshooting](#troubleshooting)

## How it works

The lyrics are still drawn by Rhylo, in Rust, not by QML. Each `rhylo widget` opens one layer surface, the **canvas**, and keeps it where it is: moving a layer surface needs a round trip to the compositor every time, which stutters. Instead, two rectangles inside the canvas say where the lyrics go:

- **content**: where the lyrics are laid out. Moving it only shifts them, so a QML item that slides or bounces takes the lyrics with it, every frame.
- **clip**: where they may show. Anything outside is cut away, with antialiased rounded corners (`radius`) and optionally feathered edges.

Both are in the canvas's own logical pixels, starting at its top left corner. A shell sends them over the widget's socket whenever its item moves, resizes, fades or is hidden.

`RhyloLyrics` makes the canvas cover exactly the window it sits in. It copies that `PanelWindow`'s screen, anchors, margins, size and layer to the widget, so an item's position in its window is also its position on the canvas, and works out the rest:

- `content` is the item's own rectangle, mapped to the window with `mapToItem`.
- `clip` is that rectangle cut by every ancestor with `clip: true`, so a `Flickable`, a `ListView` or a card with `clip: true` hides the lyrics the way it hides its other children.
- The opacity is the product of the item's and its ancestors' opacities, and the widget hides when the item or the window isn't visible.

It sends that at most once per frame and only when something changed, so a still bar costs nothing.

The widget is a Rhylo of its own. It follows the player, finds lyrics and uses your config, library, chosen syncs and offsets, and it runs whether the Rhylo window is open or not. Unless you set `interactive`, it takes no clicks (they go through to your shell) and never controls playback.

## Installing the component

Copy `assets/quickshell/Rhylo` into your Quickshell config folder, next to your `shell.qml`, and import it by folder:

```qml
import "Rhylo"
```

Quickshell only loads QML from inside the config folder, so a symlink to the repo's folder works but an `import "../somewhere"` outside it doesn't. `rhylo` needs to be on your `PATH`, or set `command` to its full path.

## A minimal config

```qml
import QtQuick
import Quickshell
import "Rhylo"

ShellRoot {
    PanelWindow {
        anchors { bottom: true; left: true; right: true }
        margins.bottom: 40
        implicitHeight: 120
        exclusionMode: ExclusionMode.Ignore
        color: "transparent"

        RhyloLyrics {
            anchors.fill: parent
            lines: 3
            align: "center"
            fontSize: 30
            shadow: 0.7
        }
    }
}
```

The component starts `rhylo widget --name default` with this window's placement and the options you set, restarts it if it exits, and stops it when Quickshell quits or reloads. The window itself stays empty and transparent: what you see is the widget's canvas right on top of it.

## `RhyloLyrics` reference

**The widget**

| Property | What it does |
| --- | --- |
| `name` | The widget's name, picking its socket and layer namespace (`rhylo-widget-NAME`). Default `"default"`. Use a different one for every `RhyloLyrics` |
| `launch` | Start and own a `rhylo widget` process. Set it to `false` to attach to one you started yourself, e.g. from your compositor's autostart. Default `true` |
| `command` | The `rhylo` binary. Default `"rhylo"` |
| `args` | More arguments for `rhylo widget`, e.g. `["--set", "lyrics.translation=on"]` |
| `socketPath` | The socket to talk to. Default `$XDG_RUNTIME_DIR/rhylo/widget-NAME.sock`; set it when the widget runs with `--base-directory` |
| `followWindow` | Give the canvas this `PanelWindow`'s placement. Default `true`. Turn it off for other windows and place the canvas with `args` |
| `canvasLayer` | Layer for the canvas, `background`, `bottom`, `top` or `overlay`. Default: the window's own layer |
| `canvasOffset` | Where the window's top left corner is on the canvas, added to every rectangle. Only needed with `followWindow: false` |
| `radius` | Corner radius of the clip, like a `Rectangle`'s |
| `shown` | `false` fades the lyrics out, `true` back in |

**The parts.** The component shows only the lyrics until you turn on more. Each takes `true`, `false` or `"auto"`, which follows the window's setting; [CLI.md](CLI.md#parts) describes them all.

| Property | Option | What it shows |
| --- | --- | --- |
| `cover` | `--cover` | The album cover |
| `animatedCover` | `--animated-cover` | The cover's animated artwork |
| `title` | `--title` | The song's title and artists |
| `source` | `--source` | Where the lyrics come from, next to the title |
| `progress` | `--progress` | The progress bar and the times |
| `buttons` | `--buttons` | Previous, play and next |
| `modes` | `--modes` | Shuffle and repeat, in the side by side layout |
| `volume` | `--volume` | The volume slider |
| `lyrics` | `--lyrics` | The lyrics, on by default |
| `messages` | `--messages` | Messages such as "Looking for lyrics" |
| `full` | `--full` | `true` turns on every part and the scenery. The canvas still follows your window |
| `interactive` | `--interactive` | `"parts"` takes clicks on the buttons, bars and lyrics, `"all"` or `true` on the whole canvas. Default `false` |

The canvas sits on top of your window, so with `"all"` it also takes the clicks meant for your own items there. A now playing card with working buttons:

```qml
RhyloLyrics {
    anchors.fill: parent
    cover: true
    title: true
    progress: true
    buttons: true
    lyrics: false
    interactive: "parts"
}
```

**The look.** Each one is the [widget option](CLI.md#rhylo-widget) of the same meaning. Left unset, it keeps the widget's default; when you change one, it is sent straight away.

| Property | Option | Example |
| --- | --- | --- |
| `lines` | `--lines` | `1` |
| `lineFocus` | `--focus` | `0.35` |
| `align` | `--align` | `"center"` |
| `padding` | `--padding` | `12` |
| `innerFade` | `--inner-fade` | `["top", "bottom"]`, `"top"` or `"none"` |
| `innerFadeSize` | `--inner-fade-size` | `48` or `"auto"` |
| `fontFamily` | `--font` | `"Inter"` |
| `fontWeight` | `--font-weight` | `"semibold"` or `600` |
| `fontSize` | `--font-size` | `22` |
| `lineHeight` | `--line-height` | `1.1` |
| `letterSpacing` | `--letter-spacing` | `0.02` |
| `italic` | `--italic` | `true` |
| `textColor` | `--color` | `"album"`, `"theme"`, `"#e8e8f0"` or a QML `color` |
| `highlightColor` | `--highlight-color` | `"#ffd479"` |
| `inactiveOpacity` | `--inactive-opacity` | `0.5` |
| `shadow` | `--shadow` | `0.6` |
| `outline` | `--outline` | `1.5` |
| `background` | `--background` | `"solid"` |
| `backgroundColor` | `--background-color` | `"#101018b0"` or a QML `color` |
| `backgroundOpacity` | `--opacity` | `0.8` |
| `hideWhenIdle` | `--hide-when-idle` | `true` |
| `idleText` | `--idle-text` | `"♪"` |
| `fadeEdges` | `--fade-edges` | `["top", "bottom"]` |
| `fadeSize` | `--fade-size` | `40` |
| `style` | `--style` | `"flow"` |
| `preset` | `--preset` | `"spicy-lyrics"` |
| `player` | `--player` | `"spotify"` |
| `offset` | `--offset` | `-150` |
| `settings` | `--set` | `({ "lyrics.translation": "on" })` |

**Read only**

| Property | What it is |
| --- | --- |
| `connected` | Talking to the widget |
| `running` | The widget process runs (with `launch`) |
| `status` | The widget's last [`state`](CLI.md#state) answer, refreshed every second, or `null` |
| `track` | What is playing, the same fields as `rhylo now-playing --json` (`title`, `cleanedTitle`, `artist`, `text`, `line`, `progress`, …), or `null`. `cleanedTitle` is the title without featured artists such as "(feat. …)" |
| `hostWindow` | The window the component is in |

The `failed(message)` signal fires when the widget refuses something, such as a value out of range. The message is also logged, like every error the widget prints, as `rhylo widget NAME: …` in `qs log`.

## The bar and popup example

`assets/quickshell/examples/shell.qml` is a working config with both:

- a **bar** across the top with a clock, a button and a single-line karaoke strip in the middle (`lines: 1`, faded at the left and right);
- a **popup**: a card under the button's corner that slides in from the right with the lyrics inside, in Flow style, with a 48 pixel inner fade at the top and bottom and cut to the card's rounded corners.

Run it straight from the repo (its `Rhylo` folder is a symlink to the component):

```sh
qs -p assets/quickshell/examples/shell.qml
qs ipc -p assets/quickshell/examples/shell.qml call rhylo toggle
```

The second line opens and closes the popup, like the button; `open` and `close` work too. Bind it to a key in your compositor.

The popup shows the canvas model: the popup window has its full size all the time and only the card inside moves. Its lyrics slide with the card, while the canvas underneath stays put. When the card is away, its `mask` lets clicks through and `opacity: 0` hides the lyrics.

## Clipping and rounded corners

Put the component inside anything with `clip: true` and the lyrics are cut to it, even when that ancestor is smaller than the component or moves on its own. Qt clips to rectangles, so the corners come from `radius`:

```qml
Rectangle {
    width: 420; height: 240
    radius: 18
    clip: true
    color: "#cc15161e"

    RhyloLyrics {
        anchors.fill: parent
        radius: 18
        lines: 4
    }
}
```

Without the component, use `--clip X,Y,W,H` and `--clip-radius` on the command line, or the socket's `geometry` command.

## Faded edges

There are two kinds of fade.

The **inner fade** is the soft gradient the app draws at the top and bottom of its lyrics, so lines don't appear out of nowhere. It is on by default. `innerFade` picks the edges (`["top", "bottom"]`, `"top"`, `"bottom"` or `"none"`) and `innerFadeSize` how far it reaches in pixels. It starts at the edges of the lyrics area, inside `padding`, and only fades the lyrics:

```qml
RhyloLyrics {
    anchors.fill: parent
    padding: 18
    innerFade: ["top", "bottom"]
    innerFadeSize: 48
}
```

`innerFadeSize` defaults to `"auto"`, the app's size: 14% of the lyrics area's height, at most 110 pixels. With `lines` it is half the gap between lines instead, so only the lines scrolling in and out fade, and a karaoke strip never cuts a line in half while it scrolls.

**Feathered clip edges** fade the clip itself, background included. `fadeEdges` feathers edges of the clip so lines fade out as they scroll away instead of being cut, and `fadeSize` sets how far the fade reaches in pixels. `["left", "right"]` suits a strip that is wider than the space it sits in. Use it on top of the inner fade when the background should fade too; for lyrics on a card of your own, the inner fade alone is enough.

## Several widgets

Every `RhyloLyrics` needs its own `name`; two with the same name fight over one widget. Each widget is a full Rhylo following the player on its own, so keep it to the ones you show. With multiple monitors, use a `Variants` over `Quickshell.screens` and put the screen in the name:

```qml
Variants {
    model: Quickshell.screens

    PanelWindow {
        required property var modelData
        screen: modelData
        anchors { top: true; left: true; right: true }
        implicitHeight: 36

        RhyloLyrics {
            anchors.fill: parent
            name: `bar-${modelData.name}`
            lines: 1
        }
    }
}
```

The canvas follows the window to its screen and comes back when the monitor is plugged in again.

## Blur with Hyprland layer rules

Each canvas has the layer namespace `rhylo-widget-NAME`, so compositor rules can match it. In Hyprland, blur only shows where the canvas isn't fully transparent, so give it a background and ignore the clear parts:

```qml
RhyloLyrics {
    name: "popup"
    background: "solid"
    backgroundColor: "#12131b80"
    radius: 20
}
```

With Hyprland's Lua config (`hyprland.lua`):

```lua
hl.layer_rule({
  match = { namespace = "^rhylo-widget-popup$" },
  blur = true,
  ignore_alpha = 0.3,
})
```

With an older `hyprland.conf`:

```ini
layerrule = blur, ^(rhylo-widget-popup)$
layerrule = ignorealpha 0.3, ^(rhylo-widget-popup)$
```

The rule syntax changes between Hyprland versions, so check the wiki for yours. When the card behind the lyrics is drawn by your shell, blur your shell's window instead and leave the widget's background off; the blur then sits under both. A `no_anim = true` rule (`noanim` in older versions) stops the compositor from animating the canvas when it opens; the widget fades itself.

## Driving the socket yourself

You don't need the component. Any QML can start a widget and talk to it with `Process` and `Socket` from `Quickshell.Io`; the component is one file you can read and change. The heart of it:

```qml
import QtQuick
import Quickshell
import Quickshell.Io

PanelWindow {
    id: win
    anchors { top: true; right: true }
    implicitWidth: 480
    implicitHeight: 300
    exclusionMode: ExclusionMode.Ignore
    color: "transparent"

    Process {
        running: true
        command: ["rhylo", "widget", "--name", "mine", "--anchor", "top,right", "--size", "480x300", "--layer", "top"]
    }

    Socket {
        id: socket
        path: `${Quickshell.env("XDG_RUNTIME_DIR")}/rhylo/widget-mine.sock`
        parser: SplitParser {
            onRead: line => console.log(line)
        }
        onConnectedChanged: if (connected) card.send()
    }

    Timer {
        interval: 500
        repeat: true
        running: !socket.connected
        onTriggered: { socket.connected = false; socket.connected = true; }
    }

    Rectangle {
        id: card
        x: 20; y: 20; width: 440; height: 260
        radius: 16
        color: "#cc101018"

        function send() {
            const r = mapToItem(win.contentItem, 0, 0, width, height);
            const box = [r.x, r.y, r.width, r.height];
            socket.write(JSON.stringify({ cmd: "geometry", content: box, clip: box, radius: 16 }) + "\n");
            socket.flush();
        }

        onXChanged: Qt.callLater(send)
        onYChanged: Qt.callLater(send)
    }
}
```

Everything the flags do, `set` does at runtime: `{"cmd": "set", "values": {"lines": 3, "style": "flow"}}`. `{"cmd": "state"}` answers with what is playing. The full list is in [CLI.md](CLI.md#the-widgets-socket).

If your window isn't a `PanelWindow` (a `PopupWindow` is placed by the compositor, so its position on screen isn't known), make the canvas yourself with `args` and set `followWindow: false` and `canvasOffset` to where your window sits on that canvas.

## Troubleshooting

**Nothing shows on GNOME.** GNOME has no `wlr-layer-shell`, so neither Quickshell's panels nor the widget can show; the widget says so and exits. Hyprland, Sway, KDE Plasma, niri, river and other wlroots-based compositors work.

**Nothing shows at all.** Run `qs log` and look for `rhylo widget NAME:` lines. `rhylo` may not be on Quickshell's `PATH` (set `command`), or another widget with the same name is running. `rhylo widget --name test` in a terminal shows the errors directly. Each widget also writes a log file; `rhylo logs show widget-NAME` prints the newest one (see [CLI.md](CLI.md#rhylo-logs)).

**The lyrics are a bit off from the item.** The canvas sits exactly where the window is when the window ignores other panels' reserved space. Bars that reserve their own space line up by themselves; other `PanelWindow`s around a reserved bar need `exclusionMode: ExclusionMode.Ignore`, as in the examples.

**Blurry or wrongly sized text on a scaled monitor.** All rectangles are in logical pixels, the same ones QML uses, and the widget draws at the monitor's real resolution, including fractional scales like 1.25. Don't multiply anything by the scale yourself. A monitor whose scale changes is picked up on the next frame.

**The lyrics stay when the window is gone.** The widget fades out when the item, its window or `shown` is hidden. If a widget outlives Quickshell (started with `launch: false`), stop it yourself, or send `{"cmd": "hide"}`.

**It uses your Rhylo settings.** The widget reads `config.json` and its live reloads, so a theme or style change in the app shows up in the widget too, unless the component or a flag sets it. Nothing the widget is sent is saved.
