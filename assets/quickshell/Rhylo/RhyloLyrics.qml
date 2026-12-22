import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

Item {
    id: root

    property string name: "default"
    property bool launch: true
    property string command: "rhylo"
    property list<string> args: []
    property string socketPath: ""
    property bool followWindow: true
    property string canvasLayer: ""
    property point canvasOffset: Qt.point(0, 0)
    property real radius: 0
    property bool shown: true

    property var full
    property var interactive
    property var cover
    property var animatedCover
    property var title
    property var source
    property var progress
    property var buttons
    property var modes
    property var volume
    property var lyrics
    property var messages
    property var lines
    property var lineFocus
    property var align
    property var padding
    property var innerFade
    property var innerFadeSize
    property var fontFamily
    property var fontWeight
    property var fontSize
    property var lineHeight
    property var letterSpacing
    property var italic
    property var textColor
    property var highlightColor
    property var inactiveOpacity
    property var shadow
    property var outline
    property var background
    property var backgroundColor
    property var backgroundOpacity
    property var hideWhenIdle
    property var idleText
    property var fadeEdges
    property var fadeSize
    property var style
    property var preset
    property var player
    property var offset
    property var settings: ({})

    readonly property bool connected: socket.connected
    readonly property bool running: proc.running
    readonly property var hostWindow: QsWindow.window
    readonly property string resolvedSocket: socketPath !== "" ? socketPath : `${Quickshell.env("XDG_RUNTIME_DIR")}/rhylo/widget-${name}.sock`
    property var status: null
    readonly property var track: status ? status.track : null

    signal failed(string message)

    readonly property var switches: ["full", "italic", "hide-when-idle"]
    readonly property var options: [
        ["full", "full"], ["interactive", "interactive"], ["cover", "cover"], ["animatedCover", "animated-cover"],
        ["title", "title"], ["source", "source"], ["progress", "progress"], ["buttons", "buttons"], ["modes", "modes"],
        ["volume", "volume"], ["lyrics", "lyrics"], ["messages", "messages"], ["lines", "lines"], ["lineFocus", "focus"], ["align", "align"], ["padding", "padding"],
        ["innerFade", "inner-fade"], ["innerFadeSize", "inner-fade-size"],
        ["fontFamily", "font"], ["fontWeight", "font-weight"], ["fontSize", "font-size"], ["lineHeight", "line-height"],
        ["letterSpacing", "letter-spacing"], ["italic", "italic"], ["textColor", "color"], ["highlightColor", "highlight-color"],
        ["inactiveOpacity", "inactive-opacity"], ["shadow", "shadow"], ["outline", "outline"], ["background", "background"],
        ["backgroundColor", "background-color"], ["backgroundOpacity", "opacity"], ["hideWhenIdle", "hide-when-idle"],
        ["idleText", "idle-text"], ["fadeEdges", "fade-edges"], ["fadeSize", "fade-size"],
        ["style", "style"], ["preset", "preset"], ["player", "player"], ["offset", "offset"]
    ]

    readonly property var placement: {
        const w = hostWindow;
        if (!followWindow || !w || w.anchors === undefined)
            return null;
        const a = w.anchors;
        const m = w.margins;
        if ((!(a.left && a.right) && w.width <= 0) || (!(a.top && a.bottom) && w.height <= 0))
            return null;
        const edges = ["top", "bottom", "left", "right"].filter(e => a[e]);
        const names = ["background", "bottom", "top", "overlay"];
        const shell = w.WlrLayershell;
        const own = shell && shell.layer !== undefined ? names[shell.layer] : (w.aboveWindows === false ? "bottom" : "top");
        return {
            "anchor": edges.length ? edges.join(",") : "none",
            "margin": [m.top, m.right, m.bottom, m.left].map(v => Math.round(v || 0)).join(","),
            "size": `${a.left && a.right ? 0 : Math.round(w.width)}x${a.top && a.bottom ? 0 : Math.round(w.height)}`,
            "output": w.screen ? w.screen.name : "any",
            "layer": root.canvasLayer !== "" ? root.canvasLayer : own
        };
    }

    readonly property var transformTick: hostWindow ? hostWindow.windowTransform : null
    property var watched: []
    property bool syncQueued: false
    property string lastGeometry: ""
    property string lastPlacement: ""

    function hex(c) {
        if (typeof c === "string")
            return c;
        const part = v => Math.round(Math.max(0, Math.min(1, v)) * 255).toString(16).padStart(2, "0");
        return `#${part(c.r)}${part(c.g)}${part(c.b)}${c.a < 1 ? part(c.a) : ""}`;
    }

    function value(key, v) {
        if (Array.isArray(v))
            return v.join(",");
        if (v !== null && typeof v === "object" && v.r !== undefined)
            return hex(v);
        return v;
    }

    function flag(key, v) {
        const text = value(key, v);
        if (switches.includes(key))
            return text === true || text === "on" ? [`--${key}`] : [];
        if (typeof text === "boolean")
            return [`--${key}`, text ? "on" : "off"];
        return [`--${key}`, String(text)];
    }

    function launchCommand() {
        let out = [command, "widget", "--name", name];
        const p = placement;
        if (p)
            for (const k of ["anchor", "margin", "size", "output", "layer"])
                if (k !== "output" || p.output !== "any")
                    out = out.concat([`--${k}`, p[k]]);
        for (const [prop, key] of options)
            if (root[prop] !== undefined && root[prop] !== null)
                out = out.concat(flag(key, root[prop]));
        for (const k in settings)
            out = out.concat(["--set", `${k}=${value(k, settings[k])}`]);
        return out.concat(Array.from(args));
    }

    function send(message) {
        if (!socket.connected)
            return;
        socket.write(JSON.stringify(message) + "\n");
        socket.flush();
    }

    function sendOption(prop, key) {
        const v = root[prop];
        if (v !== undefined && v !== null)
            send({ "cmd": "set", "key": key, "value": value(key, v) });
    }

    function sendSettings() {
        const values = {};
        for (const k in settings)
            values[k] = value(k, settings[k]);
        if (Object.keys(values).length)
            send({ "cmd": "set", "values": values });
    }

    function sendPlacement(force) {
        const p = placement;
        if (!p)
            return;
        const text = JSON.stringify(p);
        if (!force && text === lastPlacement)
            return;
        lastPlacement = text;
        send({ "cmd": "set", "values": p });
    }

    function hello() {
        lastGeometry = "";
        sendPlacement(true);
        for (const [prop, key] of options)
            sendOption(prop, key);
        sendSettings();
        sync();
        send({ "cmd": "state" });
    }

    function receive(line) {
        let reply;
        try {
            reply = JSON.parse(line);
        } catch (e) {
            return;
        }
        if (reply.ok === false) {
            console.warn(`rhylo widget ${name}: ${reply.error}`);
            failed(reply.error);
        } else if (reply.lyrics !== undefined) {
            status = reply;
        }
    }

    function intersect(a, b) {
        const x = Math.max(a[0], b[0]);
        const y = Math.max(a[1], b[1]);
        const r = Math.min(a[0] + a[2], b[0] + b[2]);
        const bottom = Math.min(a[1] + a[3], b[1] + b[3]);
        return [x, y, Math.max(0, r - x), Math.max(0, bottom - y)];
    }

    function schedule() {
        if (syncQueued)
            return;
        syncQueued = true;
        Qt.callLater(sync);
    }

    function sync() {
        syncQueued = false;
        const content = QsWindow.contentItem;
        if (!content || !socket.connected)
            return;
        const round = v => Math.round(v * 100) / 100;
        const box = it => {
            const r = it.mapToItem(content, 0, 0, it.width, it.height);
            return [r.x + canvasOffset.x, r.y + canvasOffset.y, r.width, r.height].map(round);
        };
        const own = box(root);
        let clip = own;
        let opacity = 1;
        for (let p = root; p; p = p.parent) {
            opacity *= p.opacity;
            if (p !== root && p.clip)
                clip = intersect(clip, box(p));
        }
        const geometry = {
            "content": own,
            "clip": clip.map(round),
            "radius": radius,
            "opacity": round(Math.max(0, Math.min(1, opacity))),
            "visible": root.visible && shown && !!hostWindow && hostWindow.visible
        };
        const text = JSON.stringify(geometry);
        if (text === lastGeometry)
            return;
        lastGeometry = text;
        send(Object.assign({ "cmd": "geometry" }, geometry));
    }

    function unwatch() {
        for (const it of watched) {
            for (const s of ["xChanged", "yChanged", "widthChanged", "heightChanged", "opacityChanged", "visibleChanged", "clipChanged", "scaleChanged", "rotationChanged"])
                it[s].disconnect(root.schedule);
            it.parentChanged.disconnect(root.watch);
        }
        watched = [];
    }

    function watch() {
        unwatch();
        const list = [];
        for (let p = root; p; p = p.parent) {
            for (const s of ["xChanged", "yChanged", "widthChanged", "heightChanged", "opacityChanged", "visibleChanged", "clipChanged", "scaleChanged", "rotationChanged"])
                p[s].connect(root.schedule);
            p.parentChanged.connect(root.watch);
            list.push(p);
        }
        watched = list;
        schedule();
    }

    function start() {
        if (!launch || proc.running || (followWindow && !placement))
            return;
        proc.command = launchCommand();
        proc.running = true;
    }

    onTransformTickChanged: schedule()
    onShownChanged: schedule()
    onRadiusChanged: schedule()
    onCanvasOffsetChanged: schedule()
    onPlacementChanged: {
        sendPlacement(false);
        schedule();
        start();
    }
    onSettingsChanged: sendSettings()
    onNameChanged: {
        socket.connected = false;
        proc.running = false;
    }
    onLaunchChanged: launch ? start() : (proc.running = false)

    Component.onCompleted: {
        for (const [prop, key] of options)
            root[prop + "Changed"].connect(() => root.sendOption(prop, key));
        watch();
        start();
    }

    Component.onDestruction: unwatch()

    Connections {
        target: root.hostWindow
        ignoreUnknownSignals: true

        function onVisibleChanged() {
            root.schedule();
        }
    }

    Process {
        id: proc

        stderr: SplitParser {
            onRead: line => console.warn(`rhylo widget ${root.name}: ${line}`)
        }
        onExited: {
            root.status = null;
            if (root.launch)
                restart.start();
        }
    }

    Timer {
        id: restart
        interval: 2000
        onTriggered: root.start()
    }

    Socket {
        id: socket

        path: root.resolvedSocket
        parser: SplitParser {
            onRead: line => root.receive(line)
        }
        onConnectedChanged: {
            if (connected)
                root.hello();
            else
                root.status = null;
        }
    }

    Timer {
        interval: 400
        repeat: true
        running: !socket.connected && (!root.launch || proc.running)
        onTriggered: {
            socket.connected = false;
            socket.connected = true;
        }
    }

    Timer {
        interval: 1000
        repeat: true
        running: socket.connected
        onTriggered: root.send({ "cmd": "state" })
    }
}
