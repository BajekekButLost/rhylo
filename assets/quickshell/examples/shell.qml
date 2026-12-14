import QtQuick
import Quickshell
import Quickshell.Io
import "Rhylo"

ShellRoot {
    id: shell

    property bool open: false

    IpcHandler {
        target: "rhylo"

        function toggle(): void {
            shell.open = !shell.open;
        }

        function open(): void {
            shell.open = true;
        }

        function close(): void {
            shell.open = false;
        }
    }

    SystemClock {
        id: clock
        precision: SystemClock.Minutes
    }

    PanelWindow {
        id: bar

        anchors {
            top: true
            left: true
            right: true
        }
        implicitHeight: 40
        color: "transparent"

        Rectangle {
            anchors.fill: parent
            color: "#e6181922"
        }

        Text {
            anchors.left: parent.left
            anchors.leftMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            text: Qt.formatTime(clock.date, "hh:mm")
            color: "#e8e8f0"
            font.pixelSize: 14
            font.weight: Font.DemiBold
        }

        Item {
            anchors.centerIn: parent
            width: parent.width * 0.5
            height: parent.height
            clip: true

            RhyloLyrics {
                anchors.fill: parent
                name: "bar"
                lines: 1
                align: "center"
                fontSize: 16
                padding: 2
                fadeEdges: ["left", "right"]
                fadeSize: 40
                idleText: "♪"
            }
        }

        Rectangle {
            anchors.right: parent.right
            anchors.rightMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            width: 76
            height: 26
            radius: 13
            color: shell.open ? "#f2737f" : "#2c2d3a"

            Text {
                anchors.centerIn: parent
                text: "Lyrics"
                color: "#f4f4f8"
                font.pixelSize: 12
                font.weight: Font.DemiBold
            }

            MouseArea {
                anchors.fill: parent
                onClicked: shell.open = !shell.open
            }
        }
    }

    PanelWindow {
        id: popup

        anchors {
            top: true
            right: true
        }
        margins {
            top: 52
            right: 12
        }
        implicitWidth: 460
        implicitHeight: 320
        exclusionMode: ExclusionMode.Ignore
        color: "transparent"
        mask: Region {
            item: shell.open ? card : null
        }

        Rectangle {
            id: card

            width: parent.width
            height: parent.height
            radius: 22
            color: "#eb12131b"
            clip: true
            x: shell.open ? 0 : width + 24
            opacity: shell.open ? 1 : 0

            Behavior on x {
                NumberAnimation {
                    duration: 360
                    easing.type: Easing.OutCubic
                }
            }

            Behavior on opacity {
                NumberAnimation {
                    duration: 260
                }
            }

            Text {
                id: title

                anchors.top: parent.top
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.margins: 18
                text: lyrics.track && lyrics.track.title ? `${lyrics.track.cleanedTitle || lyrics.track.title} · ${lyrics.track.artist}` : "Nothing playing"
                elide: Text.ElideRight
                color: "#9ea0b4"
                font.pixelSize: 13
                font.weight: Font.DemiBold
            }

            RhyloLyrics {
                id: lyrics

                anchors.top: title.bottom
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.topMargin: 6
                name: "popup"
                radius: 22
                style: "flow"
                fontSize: 24
                padding: 18
                lineFocus: 0.35
                innerFade: ["top", "bottom"]
                innerFadeSize: 48
                highlightColor: "album"
            }
        }
    }
}
