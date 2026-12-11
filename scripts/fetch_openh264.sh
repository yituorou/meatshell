#!/bin/sh
# Fetch Cisco's OpenH264 build for one platform and put it where the app looks
# for it.
#
#   scripts/fetch_openh264.sh <platform> <arch> <output-path>
#     platform: macos | linux | windows
#     arch:     x86_64 | aarch64
#
# The remote desktop loads this file at runtime (`src/rdp_h264.rs`) to decode
# H.264 (AVC420 / AVC444) over the graphics pipeline. Cisco's own binaries carry
# the H.264 patent coverage; a build compiled from source carries only the BSD
# license. That is why packaging ships the file instead of compiling it in.
#
# The download is checked against Cisco's published SHA-256 before it lands —
# the same value the app verifies again when it loads the file, so a tampered or
# mismatched library is refused by the client as well.
#
# Pinned to the release whose hashes the `openh264-sys2` crate accepts: a newer
# or older build would fail the client-side hash check and decode nothing.
set -eu

VERSION=2.7.0
BASE_URL="https://ciscobinary.openh264.org"

usage() {
    echo "usage: $0 <macos|linux|windows> <x86_64|aarch64> <output-path>" >&2
    exit 2
}

[ "$#" -eq 3 ] || usage
platform=$1
arch=$2
out=$3

# Cisco's archive name and the SHA-256 of the uncompressed library, from
# https://github.com/cisco/openh264/releases and the crate's `hashes-2.7.0.txt`.
case "$platform-$arch" in
    macos-aarch64)
        blob="libopenh264-$VERSION-mac-arm64.dylib"
        sha=2e1ae3cd10c08328ca03a1f304fd2a1a2a7e5658c6d5a8582101a963f7995ef0
        ;;
    macos-x86_64)
        blob="libopenh264-$VERSION-mac-x64.dylib"
        sha=31d38bcbe9348e9b44ca38dd08fa1e2af79ffce6521276449ef05e3cd39136f4
        ;;
    linux-aarch64)
        blob="libopenh264-$VERSION-linux-arm64.8.so"
        sha=9ac664b0154fd0868491c2a904397b8a05779874c0603b8b1f16ad15de1ffd82
        ;;
    linux-x86_64)
        blob="libopenh264-$VERSION-linux64.8.so"
        sha=1522f873a482923c5ec018a4415e1866898197528828c50f90fd300c94620df3
        ;;
    windows-aarch64)
        blob="openh264-$VERSION-win-arm64.dll"
        sha=2f8f11a40d1450fd5c7afc1c5e38b9f6ba6c95c47582845b16c0bfe154ed75a4
        ;;
    windows-x86_64)
        blob="openh264-$VERSION-win64.dll"
        sha=0ef5e7f3b38753b15c13afa0418d4d7805fa228e6adfd3e425bbf758cff1c288
        ;;
    *)
        echo "no OpenH264 build for $platform-$arch" >&2
        usage
        ;;
esac

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

echo "fetching $blob" >&2
curl -fsSL --retry 3 --proto '=https' -o "$tmp/$blob.bz2" "$BASE_URL/$blob.bz2"

if command -v bunzip2 >/dev/null 2>&1; then
    bunzip2 -c "$tmp/$blob.bz2" >"$tmp/$blob"
else
    python3 -c 'import bz2,sys,shutil; shutil.copyfileobj(bz2.open(sys.argv[1]), open(sys.argv[2],"wb"))' \
        "$tmp/$blob.bz2" "$tmp/$blob"
fi

actual=$(sha256 "$tmp/$blob")
if [ "$actual" != "$sha" ]; then
    echo "OpenH264 checksum mismatch for $blob" >&2
    echo "  expected $sha" >&2
    echo "  got      $actual" >&2
    exit 1
fi

# The caller may pass a path inside a bundle that does not exist yet. BSD
# `install` has no `-D`, so the directory is made first.
mkdir -p "$(dirname "$out")"
cp "$tmp/$blob" "$out"
chmod 644 "$out"
echo "openh264: $out" >&2
