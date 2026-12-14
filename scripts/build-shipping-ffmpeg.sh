#!/usr/bin/env bash
# Build the standalone local media converter, and bundle the exact source and
# configuration alongside it. Invoked by both desktop installer workflows.
set -euo pipefail
target=${1:?pass the target triple}
repo=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
version=8.0.4
archive="ffmpeg-$version.tar.xz"
expected=4ac09a40b68b0d5328c195b264ed92021d821bfc26dfba80c3be25c47aec2e3a
cd "$work"
curl --fail --location --retry 3 --silent --show-error "https://ffmpeg.org/releases/$archive" -o "$archive"
hash() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }
test "$(hash "$archive")" = "$expected"
tar xf "$archive"
cd "ffmpeg-$version"
extra=()
suffix=
case "$target" in
  x86_64-pc-windows-msvc) extra+=(--target-os=mingw32 --disable-pthreads --enable-w32threads --extra-ldflags=-static); suffix=.exe ;;
  aarch64-apple-darwin) extra+=(--arch=aarch64) ;;
  x86_64-unknown-linux-gnu) ;;
  *) exit 2 ;;
esac
./configure --disable-autodetect --disable-network --disable-gpl --disable-nonfree \
    --disable-programs --enable-ffmpeg --disable-doc --disable-debug --disable-x86asm \
    --disable-ffplay --disable-ffprobe --disable-avdevice \
    --disable-encoders --enable-encoder=aac,pcm_s16le,pcm_f32le \
    --disable-muxers --enable-muxer=mp4,wav,ipod,adts,null \
    --disable-filters --enable-filter=aresample,aformat,anull,atrim,asetpts,volume,concat,anullsrc "${extra[@]}"
make -j4 ffmpeg$suffix
binary="$repo/frontend/src-tauri/binaries/ffmpeg-$target$suffix"
notices="$repo/frontend/src-tauri/third-party/ffmpeg-build"
mkdir -p "$(dirname "$binary")" "$notices"
cp "ffmpeg$suffix" "$binary"
cp "../$archive" COPYING.LGPLv2.1 "$repo/scripts/build-shipping-ffmpeg.sh" "$notices/"
"$binary" -buildconf > "$notices/configuration.txt" 2>&1
echo "$expected  $archive" > "$notices/SHA256SUMS"
actual=$(hash "$binary")
echo "$actual  ffmpeg$suffix" >> "$notices/SHA256SUMS"
if [[ -n "${GITHUB_ENV:-}" ]]; then echo "SPOKEN_BUILT_FFMPEG_SHA256=$actual" >> "$GITHUB_ENV"; fi
