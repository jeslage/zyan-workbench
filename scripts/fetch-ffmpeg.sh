#!/bin/sh
# Downloads the ffmpeg binary the export uses into binaries/ (gitignored). Apple Silicon only.
# The preview decodes with the ffmpeg libraries linked into the app; only the export still runs this binary
# (it has the x264 and AAC encoders, which the linked LGPL build leaves out).
set -eu

[ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || { echo "zyan builds on Apple Silicon Macs only" >&2; exit 1; }

URL=https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-darwin-arm64.gz
SHA256=a90e3db6a3fd35f6074b013f948b1aa45b31c6375489d39e572bea3f18336584
DEST="$(cd "$(dirname "$0")/.." && pwd)/binaries/ffmpeg-aarch64-apple-darwin"

if [ -f "$DEST" ] && [ "$(shasum -a 256 "$DEST" | cut -d' ' -f1)" = "$SHA256" ]; then
    exit 0
fi
mkdir -p "$(dirname "$DEST")"
TMP="$DEST.download"
curl -fsSL "$URL" | gunzip > "$TMP"
if [ "$(shasum -a 256 "$TMP" | cut -d' ' -f1)" != "$SHA256" ]; then
    rm -f "$TMP"
    echo "ffmpeg download does not match the pinned checksum" >&2
    exit 1
fi
chmod +x "$TMP"
mv "$TMP" "$DEST"
echo "ffmpeg ready: $DEST"
