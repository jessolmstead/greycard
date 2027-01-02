# Native Linux packages beside the tarball and AppImage

Discussion 817.

## The case

Fedora and Debian users install from a package their package manager
can remove and upgrade, not a tarball with an `install.sh` or a file to
mark executable. Each Linux leg of the release now also ships
`greycard-<version>-<arch>-linux.rpm` and `.deb`, for `x86_64` and
`aarch64`.

## The decision

- **From the tarball's staging directory.** `scripts/linux-packages.sh`
  takes what `scripts/package.sh` staged, so the packages carry the same
  binaries, runtime, desktop entry, icons, MIME type, license, and
  notices as the tarball and the AppImage. It rolls both formats with
  nFPM, fetched at a pinned release and checked against its SHA-256,
  as `scripts/appimage.sh` fetches appimagetool, so one Ubuntu runner
  builds both without rpmbuild.
- **A private directory.** The binaries and `libonnxruntime.so` (and
  `libwebgpu_dawn.so` on `x86_64`) go into `/usr/lib/greycard/`, with
  links in `/usr/bin/`. Both binaries canonicalize `current_exe()` and
  look for ONNX Runtime beside what it resolves to, and Dawn is found
  through `$ORIGIN`, so no shared library lands in `/usr/bin/` or on
  the system's library path. The package owns its two directories,
  which an RPM otherwise leaves behind on removal.
- **What it depends on.** The libraries the binaries link (glibc,
  fontconfig, libgcc, libstdc++ for ONNX Runtime): by soname for RPM, by
  package for DEB, with glibc at 2.35, the floor
  `scripts/glibc-floor.sh` holds the release's binaries to, so a system
  too old is refused at install rather than failing at start. The Vulkan
  loader, Mesa's Vulkan drivers (lavapipe among them, so a machine
  without a GPU still draws), and xkbcommon are recommended rather than
  required: Slint loads them at run time, so the command line starts
  without them.
- **Desktop caches.** A post-install and post-remove script refreshes
  the desktop, MIME, and icon caches where their tools exist, and never
  fails the install.
- **Names.** As the tarball is named, `<arch>-linux` with `x86_64` or
  `aarch64`, rather than each format's own convention
  (`greycard_<version>_amd64.deb`, `greycard-<version>-1.x86_64.rpm`):
  one scheme on the release page and in its globs, which issue 480
  keeps as it is for now.
- **Checked before upload.** `scripts/linux-packages-check.sh`
  installs each package in a clean container (`ubuntu:24.04`, the
  release runner's own system and glibc floor, for the DEB;
  `fedora:44` for the RPM) without its recommended packages, starts
  `greycard --version` and `greycard-ui --version` from `/usr/bin/`,
  checks the command line finds ONNX Runtime, checks the desktop files
  are in place, removes it, and checks nothing is left. A clean
  container fails on a library the runner happens to have and the
  package does not ask for.
- **Non-blocking at first.** In `release.yml` the package steps may fail
  without failing the Linux leg (`continue-on-error`). A package is
  uploaded only once its check passed, and the release takes whichever
  packages came up, so the tarball and AppImage ship either way; the
  checksums step reads the packages' globs without `failglob`, and the
  release uploads exactly the list it summed. Once they have been in use
  for a release or two, they can hold the release up as the others do.
  `aarch64-linux-package.yml` builds them from any branch, failing the
  run where they fail, so a tester never gets an unchecked one.

## Verified

- `greycard-0.14.1-1.aarch64.rpm`, built by an earlier version of the
  script, installed with `dnf` on Fedora 44 `aarch64`; the editor and
  the command line start from `/usr/bin/`.
- The script run on Ubuntu 22.04 `x86_64` against the 0.14.1 release's
  own `x86_64` tarball, checked against its `SHA256SUMS`: both packages
  built, the RPM owns its two directories, and the DEB's control fields
  are as above. From the DEB unpacked, both `/usr/bin/` links resolve
  into `/usr/lib/greycard/` and start, and `greycard models` finds ONNX
  Runtime beside the binary it resolves to; `apt-get install
  --simulate` resolves every dependency.
- Not yet: the container check on a runner (the first
  `aarch64-linux-package.yml` run), a real install on Debian or Ubuntu,
  and the RPM on `x86_64`.
