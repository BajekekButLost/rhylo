#!/bin/sh
set -eu

if [ $# -ne 2 ]; then
    echo "usage: pack.sh <stage folder> <output without extension>" >&2
    exit 2
fi

stage=$(cd "$1" && pwd)
mkdir -p "$(dirname "$2")"
out=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM

number() {
    n=$1
    i=0
    while [ $i -lt 8 ]; do
        printf "\\$(printf '%03o' $((n % 256)))"
        n=$((n / 256))
        i=$((i + 1))
    done
}

size() {
    wc -c <"$1" | tr -d ' '
}

mkdir "$work/Rhylo"
cp -R "$stage/." "$work/Rhylo/"
printf 'portable' >"$work/Rhylo/rhylo-origin"
rm -f "$out.zip"
(cd "$work" && zip -q -9 -r "$out.zip" Rhylo)

tar --format=ustar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner \
    -cf "$work/payload.tar" -C "$stage" rhylo-ffmpeg rhylo-license.txt
zstd -q -19 --long=27 -T0 "$work/payload.tar" -o "$work/payload.zst"

{
    cat "$stage/rhylo.exe" "$work/payload.zst"
    number "$(size "$stage/rhylo.exe")"
    number "$(size "$work/payload.zst")"
    number "$(size "$work/payload.tar")"
    printf 'RHYLO-SETUP-0001'
} >"$out-setup.exe"

ls -l "$out.zip" "$out-setup.exe"
