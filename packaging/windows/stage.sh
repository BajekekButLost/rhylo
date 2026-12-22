#!/bin/sh
set -eu

FFMPEG_TAG="autobuild-2026-11-30-12-45"
FFMPEG_FILE="ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1.zip"
FFMPEG_SHA256="6a8af335105d39a89a4314b03d913e5e2d37a54301ba3c88e9d4a02b04fdced7"

if [ $# -ne 2 ]; then
    echo "usage: stage.sh <rhylo.exe> <stage folder>" >&2
    exit 2
fi

exe="$1"
stage="$2"
here=$(cd "$(dirname "$0")" && pwd)
tools="$stage/rhylo-ffmpeg"
cache="${RHYLO_DOWNLOADS:-$stage/../downloads}"

rm -rf "$stage"
mkdir -p "$tools" "$cache"

archive="$cache/$FFMPEG_FILE"
if ! echo "$FFMPEG_SHA256  $archive" | sha256sum -c --status 2>/dev/null; then
    curl -fsSL --retry 3 -o "$archive" "https://github.com/BtbN/FFmpeg-Builds/releases/download/$FFMPEG_TAG/$FFMPEG_FILE"
    echo "$FFMPEG_SHA256  $archive" | sha256sum -c --quiet
fi

unzip -q -j "$archive" '*/bin/ffmpeg.exe' '*/bin/ffprobe.exe' '*/bin/*.dll' '*/LICENSE.txt' -d "$tools"
cat >"$tools/README.txt" <<EOF
This folder holds an unmodified LGPL build of FFmpeg that Rhylo runs to play
animated covers and videos. FFmpeg is a separate program with its own license,
see LICENSE.txt.

Build:  https://github.com/BtbN/FFmpeg-Builds/releases/tag/$FFMPEG_TAG
File:   $FFMPEG_FILE
Source: https://github.com/FFmpeg/FFmpeg
EOF

install -m755 "$exe" "$stage/rhylo.exe"
install -m644 "$here/../../LICENSE" "$stage/rhylo-license.txt"
