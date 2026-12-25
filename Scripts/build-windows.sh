#!/bin/bash
# Cross-build the Windows x64 executable from macOS.
#
# LLVM-MinGW is the Windows toolchain: a single download, no Homebrew, no
# Windows machine. Rust's GNU target asks the linker for libgcc and libgcc_eh,
# which LLVM-MinGW does not ship; the shims point those names at LLVM's
# libunwind, which provides the same unwinder.
#
# Set DIFFLENS_CROSS_DIR to keep the toolchain somewhere other than
# ~/.cache/difflens-cross.
set -euo pipefail
cd "$(dirname "$0")/.."

TARGET=x86_64-pc-windows-gnu
LLVM_MINGW_VERSION="${LLVM_MINGW_VERSION:-20261215}"
CROSS_DIR="${DIFFLENS_CROSS_DIR:-$HOME/.cache/difflens-cross}"
TOOLCHAIN="$CROSS_DIR/llvm-mingw-$LLVM_MINGW_VERSION-ucrt-macos-universal"
SHIMS="$CROSS_DIR/shims"

for tool in cargo rustup curl tar python3; do
  command -v "$tool" >/dev/null || { echo "$tool is required" >&2; exit 1; }
done

# 1. The Rust standard library for the target.
rustup target add "$TARGET"

# 2. The Windows toolchain: one archive, no installer.
if [ ! -x "$TOOLCHAIN/bin/x86_64-w64-mingw32-gcc" ]; then
  mkdir -p "$CROSS_DIR"
  archive="$CROSS_DIR/llvm-mingw.tar.xz"
  url="https://github.com/mstorsjo/llvm-mingw/releases/download/$LLVM_MINGW_VERSION/llvm-mingw-$LLVM_MINGW_VERSION-ucrt-macos-universal.tar.xz"
  echo "Downloading LLVM-MinGW $LLVM_MINGW_VERSION"
  curl -fSL --retry 3 -o "$archive" "$url"
  tar xf "$archive" -C "$CROSS_DIR"
  rm -f "$archive"
fi

# 3. libgcc and libgcc_eh, under the names Rust's linker line uses.
mkdir -p "$SHIMS"
for name in libgcc.a libgcc_eh.a; do
  ln -sf "$TOOLCHAIN/x86_64-w64-mingw32/lib/libunwind.a" "$SHIMS/$name"
done

# 4. The build. crt-static keeps the GCC runtime out of the executable, so the
# result is one file with no runtime DLLs to ship beside it. The toolchain is
# on PATH because the windows-sys build scripts call its dlltool.
export PATH="$TOOLCHAIN/bin:$PATH"
export WINDRES="$TOOLCHAIN/bin/x86_64-w64-mingw32-windres"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$TOOLCHAIN/bin/x86_64-w64-mingw32-gcc"
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-L$SHIMS -C target-feature=+crt-static"
cargo build --release --locked -p difflens --target "$TARGET"

exe="target/$TARGET/release/difflens.exe"
[ -f "$exe" ] || { echo "the build produced no $exe" >&2; exit 1; }
file "$exe"
python3 scripts/check-windows-icon.py "$exe"
printf '%s\n' "$PWD/$exe"
