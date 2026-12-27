#!/bin/bash
# Export the shared and macOS masters, then package the Windows icon.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
xcrun swift -module-cache-path "$tmp/modules" scripts/icon-master.swift "$tmp/icon.png" "$tmp/icon-macos.png"
cp "$tmp/icon.png" "$tmp/icon-macos.png" assets/
sizes=(16 20 24 32 40 48 64 96 128 256)
for size in "${sizes[@]}"; do
  sips -z "$size" "$size" assets/icon.png --out "$tmp/$size.png" >/dev/null
done

# Package the PNG frames in a single ICO directory. Zero denotes 256 px.
python3 - "$tmp" "${sizes[@]}" <<'PY'
from pathlib import Path
from struct import pack
from sys import argv

sizes = list(map(int, argv[2:]))
header = bytearray(pack('<HHH', 0, 1, len(sizes)))
frames = bytearray()
start = 6 + 16 * len(sizes)
for size in sizes:
    png = (Path(argv[1]) / f'{size}.png').read_bytes()
    header += pack('<BBBBHHII', size % 256, size % 256, 0, 0, 1, 32, len(png), start + len(frames))
    frames += png
Path('assets/icon.ico').write_bytes(header + frames)
PY
