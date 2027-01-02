#!/bin/sh
# Build native Linux .rpm and .deb packages from the staging directory
# scripts/package.sh rolled.
#
#     cargo build --release -p greycard-ui -p greycard-cli
#     scripts/ort-dylib.sh release
#     scripts/package.sh [version]
#     scripts/linux-packages.sh [version]
#
# package.sh leaves its staging directory beside the tarball, and this
# takes that, so the RPM and DEB carry the exact same binaries, runtime
# library, desktop entry, icons, MIME type, license, and notices as the
# tarball and AppImage. Set LINUX_PACKAGE_FORMATS to a space-separated
# subset of "rpm deb" to build only one format (both by default).
#
# Named as the tarball is, greycard-<version>-<arch>-linux.rpm and
# .deb, with x86_64 or aarch64 in the name for both (the package's own
# architecture is amd64 or arm64 for dpkg), so the release's globs and
# the file names a download page lists stay one scheme (issue 480).
# scripts/linux-packages-check.sh installs each in a clean container,
# starts both binaries, and removes it again.
#
# Installed layout:
#
#   /usr/lib/greycard/   greycard-ui, greycard, and libonnxruntime.so
#                        (plus libwebgpu_dawn.so on x86_64) side by side:
#                        both binaries canonicalize current_exe() on Unix
#                        and look for ONNX Runtime beside themselves, and
#                        it finds Dawn through $ORIGIN. Keeping them in a
#                        private directory avoids putting shared libraries
#                        in /usr/bin.
#   /usr/bin/            symlinks to ../lib/greycard/greycard-ui and
#                        ../lib/greycard/greycard.
#   /usr/share/          desktop entry, scalable app and sidecar icons,
#                        MIME package, and doc/greycard/ notices.
#
# Built with nFPM, fetched once into target/nfpm/ at a pinned release
# and checked against its SHA-256, so the script builds both .rpm and
# .deb cleanly on any x86_64 or aarch64 Linux host without rpmbuild or
# dpkg-deb host quirks.

set -eu

cd "$(dirname "$0")/.."

if command -v rustc >/dev/null 2>&1; then
    host=$(rustc -vV | sed -n 's/^host: //p')
    arch=${host%%-*}
else
    arch=$(uname -m)
    host="$arch-unknown-linux-gnu"
fi

nfpm_version=2.49.2
case "$host" in
x86_64-*-linux-*)
    nfpm_arch=amd64
    nfpm_asset="nfpm_${nfpm_version}_Linux_x86_64.tar.gz"
    nfpm_sha256=494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15
    beside="libonnxruntime.so libwebgpu_dawn.so"
    ;;
aarch64-*-linux-*)
    nfpm_arch=arm64
    nfpm_asset="nfpm_${nfpm_version}_Linux_arm64.tar.gz"
    nfpm_sha256=c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde
    beside="libonnxruntime.so"
    ;;
*)
    echo "linux-packages.sh: native packages are x86_64 or aarch64 Linux only; this host is $host" >&2
    exit 1
    ;;
esac
nfpm_url="https://github.com/goreleaser/nfpm/releases/download/v${nfpm_version}/${nfpm_asset}"

crate=
if command -v cargo >/dev/null 2>&1; then
    meta=$(cargo metadata --format-version 1 --no-deps)
    if command -v jq >/dev/null 2>&1; then
        crate=$(printf '%s' "$meta" |
            jq -r '.packages[] | select(.name == "greycard-ui") | .version')
    else
        crate=$(printf '%s' "$meta" | tr '{' '\n' |
            sed -n 's/.*"name":"greycard-ui","version":"\([^"]*\)".*/\1/p' |
            head -n 1)
    fi
else
    crate=$(awk '
        /^\[workspace\.package\]/ { in_ws = 1; next }
        /^\[/ { in_ws = 0 }
        in_ws && /^version[[:space:]]*=/ {
            gsub(/^[^"]*"|".*$/, "")
            print
            exit
        }
    ' Cargo.toml)
fi
if [ -z "$crate" ]; then
    echo "linux-packages.sh: could not determine workspace version" >&2
    exit 1
fi
version=${1:-$crate}
if [ "$version" != "$crate" ]; then
    echo "linux-packages.sh: asked for $version, but the workspace is at $crate." >&2
    exit 1
fi

formats=${LINUX_PACKAGE_FORMATS:-"rpm deb"}
for fmt in $formats; do
    case "$fmt" in
    rpm | deb) ;;
    *)
        echo "linux-packages.sh: unsupported format '$fmt' (expected rpm or deb)" >&2
        exit 1
        ;;
    esac
done

stage="target/dist/greycard-$version-$arch-linux"
cfg="target/dist/greycard-$version-$arch-linux.nfpm.yaml"
tools="target/nfpm"
nfpm_tar="$tools/$nfpm_asset"
nfpm_bin="$tools/nfpm-${nfpm_version}-${nfpm_arch}"

shipped="greycard-ui greycard $beside"
bins=
for f in $shipped; do
    bins="$bins $stage/bin/$f"
done
# Split on purpose: one word a file, and none has a space.
# shellcheck disable=SC2086
for f in $bins \
    "$stage/share/applications/greycard.desktop" \
    "$stage/share/icons/hicolor/scalable/apps/greycard.svg" \
    "$stage/share/icons/hicolor/scalable/mimetypes/application-x-greycard-edit.svg" \
    "$stage/share/mime/packages/greycard.xml" \
    "$stage/LICENSE" \
    "$stage/THIRD-PARTY-NOTICES" \
    "$stage/README.md"; do
    if [ ! -f "$f" ]; then
        echo "linux-packages.sh: $f is missing; run scripts/package.sh first" >&2
        exit 1
    fi
done

if [ ! -x "$nfpm_bin" ] ||
    [ ! -f "$nfpm_tar" ] ||
    [ "$(sha256sum "$nfpm_tar" | cut -d' ' -f1)" != "$nfpm_sha256" ]; then
    mkdir -p "$tools"
    rm -f "$nfpm_tar" "$nfpm_tar.part" "$nfpm_bin"
    curl --fail --location --silent --show-error --retry 3 --max-time 600 \
        -o "$nfpm_tar.part" "$nfpm_url"
    got=$(sha256sum "$nfpm_tar.part" | cut -d' ' -f1)
    if [ "$got" != "$nfpm_sha256" ]; then
        rm -f "$nfpm_tar.part"
        echo "linux-packages.sh: $nfpm_url has SHA-256 $got, not the pinned $nfpm_sha256" >&2
        exit 1
    fi
    mv "$nfpm_tar.part" "$nfpm_tar"
    tar -xzf "$nfpm_tar" -C "$tools" nfpm
    mv "$tools/nfpm" "$nfpm_bin"
    chmod 0755 "$nfpm_bin"
fi

# Commit timestamp for reproducible package headers and file mtimes.
SOURCE_DATE_EPOCH=$(git log -1 --format=%ct 2>/dev/null) || SOURCE_DATE_EPOCH=
[ -n "$SOURCE_DATE_EPOCH" ] || SOURCE_DATE_EPOCH=0
export SOURCE_DATE_EPOCH

cat >"$cfg" <<EOF
name: greycard
arch: $nfpm_arch
platform: linux
version: "$version"
release: "1"
section: graphics
priority: optional
maintainer: "Jess Olmstead <jess@jessolmstead.com>"
description: |
  A raw editor that gets the light right.
  Includes the greycard-ui editor, the greycard command-line tool,
  desktop integration, and the ONNX Runtime library for learned tools.
homepage: "https://greycard.org"
license: "GPL-3.0-or-later"
contents:
  # Owned, so removing the package takes them away: an RPM owns no
  # directory it is not told to, and leaves them behind empty.
  - dst: /usr/lib/greycard
    type: dir
    file_info:
      mode: 0755
  - dst: /usr/share/doc/greycard
    type: dir
    file_info:
      mode: 0755
  - src: "$stage/bin/greycard-ui"
    dst: /usr/lib/greycard/greycard-ui
    file_info:
      mode: 0755
  - src: "$stage/bin/greycard"
    dst: /usr/lib/greycard/greycard
    file_info:
      mode: 0755
EOF

for l in $beside; do
    cat >>"$cfg" <<EOF
  - src: "$stage/bin/$l"
    dst: /usr/lib/greycard/$l
    file_info:
      mode: 0644
EOF
done

cat >>"$cfg" <<EOF
  - src: ../lib/greycard/greycard-ui
    dst: /usr/bin/greycard-ui
    type: symlink
  - src: ../lib/greycard/greycard
    dst: /usr/bin/greycard
    type: symlink
  - src: "$stage/share/applications/greycard.desktop"
    dst: /usr/share/applications/greycard.desktop
    file_info:
      mode: 0644
  - src: "$stage/share/icons/hicolor/scalable/apps/greycard.svg"
    dst: /usr/share/icons/hicolor/scalable/apps/greycard.svg
    file_info:
      mode: 0644
  - src: "$stage/share/icons/hicolor/scalable/mimetypes/application-x-greycard-edit.svg"
    dst: /usr/share/icons/hicolor/scalable/mimetypes/application-x-greycard-edit.svg
    file_info:
      mode: 0644
  - src: "$stage/share/mime/packages/greycard.xml"
    dst: /usr/share/mime/packages/greycard.xml
    file_info:
      mode: 0644
  - src: "$stage/LICENSE"
    dst: /usr/share/doc/greycard/LICENSE
    file_info:
      mode: 0644
  - src: "$stage/THIRD-PARTY-NOTICES"
    dst: /usr/share/doc/greycard/THIRD-PARTY-NOTICES
    file_info:
      mode: 0644
  - src: "$stage/README.md"
    dst: /usr/share/doc/greycard/README.md
    file_info:
      mode: 0644
scripts:
  postinstall: packaging/linux/update-desktop.sh
  postremove: packaging/linux/update-desktop.sh
rpm:
  group: Applications/Multimedia
  summary: "A raw editor that gets the light right"
# glibc at the floor the release holds the binaries to
# (scripts/glibc-floor.sh 2.35), so a package manager refuses a system
# too old rather than installing what will not start.
overrides:
  rpm:
    depends:
      - libc.so.6(GLIBC_2.35)(64bit)
      - libfontconfig.so.1()(64bit)
      - libgcc_s.so.1()(64bit)
      - libstdc++.so.6()(64bit)
    # The Vulkan loader, a driver for it (Mesa's, lavapipe among them,
    # so a machine with no GPU still draws), and the keyboard. Slint
    # loads them at run time, so --version and the command line start
    # without them.
    recommends:
      - libvulkan.so.1()(64bit)
      - mesa-vulkan-drivers
      - libxkbcommon.so.0()(64bit)
  deb:
    depends:
      - libc6 (>= 2.35)
      - libfontconfig1
      - libgcc-s1
      - libstdc++6
    recommends:
      - libvulkan1
      - mesa-vulkan-drivers
      - libxkbcommon0
EOF

for fmt in $formats; do
    out="$stage.$fmt"
    rm -f "$out"
    "$nfpm_bin" package --config "$cfg" --packager "$fmt" --target "$out"
    echo "$out"
done
