#!/bin/sh
# Refresh the system desktop, MIME, and hicolor icon caches after
# installing or removing the package. Each tool is optional and non-fatal.
set -eu

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database /usr/share/applications 2>/dev/null || true
fi
if command -v update-mime-database >/dev/null 2>&1 &&
    [ -d /usr/share/mime/packages ]; then
    update-mime-database /usr/share/mime 2>/dev/null || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1 &&
    [ -f /usr/share/icons/hicolor/index.theme ]; then
    gtk-update-icon-cache -f -t /usr/share/icons/hicolor 2>/dev/null || true
fi
