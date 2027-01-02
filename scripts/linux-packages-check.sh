#!/bin/sh
# Install a package scripts/linux-packages.sh rolled, start both
# binaries from the installed paths, and remove it again, in a clean
# container of a system it is for: what the release runs on its runner
# before the package goes up, as windows-setup-check.ps1 does for the
# Windows installer.
#
#     scripts/linux-packages-check.sh target/dist/greycard-<version>-<arch>-linux.deb
#     scripts/linux-packages-check.sh target/dist/greycard-<version>-<arch>-linux.rpm
#
# A .deb goes into ubuntu:24.04, the release runner's own system and so
# its glibc floor, and a .rpm into fedora:44; DEB_IMAGE and RPM_IMAGE
# name others. Clean, so a library the runner has and the package does
# not ask for fails here rather than on a tester's machine. Installed
# without the recommended packages, so what it depends on alone has to
# be enough to start both binaries (the Vulkan loader, a driver, and the
# keyboard are loaded only once the window opens). Needs docker.
#
# Checked: both /usr/bin commands are links into /usr/lib/greycard/ and
# start; the command line finds ONNX Runtime beside the binary it
# resolves to; the desktop entry, icon, and MIME type are where a
# desktop looks; and the removal takes all of it away.

set -eu

if [ "${1:-}" = --inside ]; then
    kind=$2
    pkg=$3
    case "$kind" in
    deb)
        export DEBIAN_FRONTEND=noninteractive
        apt-get update -qq
        apt-get install -y -qq --no-install-recommends "$pkg"
        ;;
    rpm)
        dnf install -y -q --setopt=install_weak_deps=False "$pkg"
        ;;
    esac
    for b in greycard greycard-ui; do
        target=$(readlink -f "/usr/bin/$b")
        if [ "$target" != "/usr/lib/greycard/$b" ]; then
            echo "linux-packages-check.sh: /usr/bin/$b resolves to $target" >&2
            exit 1
        fi
        "/usr/bin/$b" --version
    done
    # Without ONNX Runtime found beside the binary, the command line
    # says the AI features are off; the models need not be there.
    data=$(mktemp -d)
    XDG_DATA_HOME="$data" greycard models 2>"$data/models.err" || true
    cat "$data/models.err" >&2
    if grep -q 'AI features are off' "$data/models.err"; then
        echo "linux-packages-check.sh: the installed greycard does not find ONNX Runtime" >&2
        exit 1
    fi
    installed="/usr/bin/greycard /usr/bin/greycard-ui /usr/lib/greycard
        /usr/share/applications/greycard.desktop
        /usr/share/icons/hicolor/scalable/apps/greycard.svg
        /usr/share/mime/packages/greycard.xml
        /usr/share/doc/greycard"
    for f in $installed; do
        if [ ! -e "$f" ]; then
            echo "linux-packages-check.sh: $f is not installed" >&2
            exit 1
        fi
    done
    case "$kind" in
    deb) apt-get remove -y -qq greycard ;;
    rpm) dnf remove -y -q greycard ;;
    esac
    for f in $installed; do
        if [ -e "$f" ] || [ -L "$f" ]; then
            echo "linux-packages-check.sh: $f is left after the removal" >&2
            exit 1
        fi
    done
    echo "linux-packages-check.sh: $pkg installed, started, and removed"
    exit 0
fi

if [ $# -ne 1 ] || [ ! -f "$1" ]; then
    echo "usage: scripts/linux-packages-check.sh <package.deb|package.rpm>" >&2
    exit 1
fi
case "$1" in
*.deb)
    kind=deb
    image=${DEB_IMAGE:-ubuntu:24.04}
    ;;
*.rpm)
    kind=rpm
    image=${RPM_IMAGE:-fedora:44}
    ;;
*)
    echo "linux-packages-check.sh: $1 is neither a .deb nor a .rpm" >&2
    exit 1
    ;;
esac

dir=$(cd "$(dirname "$1")" && pwd)
name=$(basename "$1")
here=$(cd "$(dirname "$0")" && pwd)
docker run --rm \
    -v "$dir:/pkg:ro" \
    -v "$here/linux-packages-check.sh:/check.sh:ro" \
    "$image" sh /check.sh --inside "$kind" "/pkg/$name"
