#!/bin/bash
# Build a GUI-only Windows x64 application on macOS with the static MSVC runtime.
set -euo pipefail
cd "$(dirname "$0")/.."
triple=x86_64-pc-windows-msvc
target="${CARGO_TARGET_DIR:-$PWD/target}"
sdk="${DIFFLENS_MSVC_SDK:-$target/msvc-sdk}"
mkdir -p "$sdk/lib"
if ! rustup target list --installed | grep -qx "$triple"; then
  rustup target add "$triple"
fi

# Use only x64 link libraries. No SDK tools, headers or DLLs are installed.
python3 - "$sdk" <<'PY'
import hashlib
from pathlib import Path
import subprocess
import sys
from zipfile import ZipFile

directory = Path(sys.argv[1])
crt = 'f01f701a7bcd9587a340898c851424f6a52bb913a70c185ff0d5bf0288c5831a'
sdk = 'ad6ce90ff94010699d29548b3c2b1e52c89eb81143e2199155d9a5c38001b52b'
packages = [
    ('crt.vsix', crt, 'https://download.visualstudio.microsoft.com/download/pr/67cf767c-5e71-47c2-a54a-cd5631e28942/'
        + crt + '/Microsoft.VC.14.44.17.14.CRT.x64.Desktop.base.vsix'),
    ('sdk.nupkg', sdk, 'https://api.nuget.org/v3-flatcontainer/microsoft.windows.sdk.cpp.x64/'
        '10.0.26100.7705/microsoft.windows.sdk.cpp.x64.10.0.26100.7705.nupkg'),
]
for name, digest, url in packages:
    package = directory / name
    if not package.exists() or hashlib.sha256(package.read_bytes()).hexdigest() != digest:
        subprocess.run(['curl', '-fSL', '--retry', '2', '-o', str(package), url], check=True)
    if hashlib.sha256(package.read_bytes()).hexdigest() != digest:
        sys.exit(f'Checksum mismatch for {name}')
    with ZipFile(package) as archive:
        for entry in archive.namelist():
            path = Path(entry)
            if path.parent.name == 'x64' and path.suffix.lower() == '.lib':
                dest = directory / 'lib' / path.name.lower()
                data = archive.read(entry)
                if not dest.exists() or dest.read_bytes() != data:
                    dest.write_bytes(data)
PY

export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=rust-lld
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static -L native=$sdk/lib"
cargo rustc --locked --release -p difflens --bin difflens --target "$triple" -- -C link-arg=/DEBUG:NONE
exe="$target/$triple/release/difflens.exe"
# Refuse to publish a package that would require a redistributable or sidecar.
file "$exe" | grep -F 'PE32+ executable (GUI) x86-64'
python3 scripts/check-windows-icon.py "$exe"
imports=$(xcrun llvm-objdump -p "$exe" | awk '/DLL Name:/ {print tolower($3)}')
test -n "$imports"
if echo "$imports" | grep -Ei '^(api-ms-win-crt-|msvcr|msvcp|vcruntime|ucrtbase|concrt|libgcc|libstdc|libwinpthread|libunwind|clang_rt|rustc_|std-)'; then
  echo "Unexpected runtime dependency" >&2
  exit 1
fi
mkdir -p "$target/release"
cp "$exe" "$target/release/DiffLens-x64.exe"
echo "$target/release/DiffLens-x64.exe"
