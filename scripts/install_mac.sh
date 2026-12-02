#!/bin/bash
# Vid-Ripper installer for Mac.
# Finds the newest Vid-Ripper in the Downloads folder (the Mac dmg or zip from the GitHub Releases
# page, an old artifact zip, or an already unpacked .app), copies it to Applications, and removes
# the quarantine flag from it, so Gatekeeper does not block it.
# If Downloads has nothing but the app is already in Applications (e.g. dragged there from the
# dmg), it only removes the quarantine flag.
#
# Run it in Terminal with the word "bash" (a downloaded file is not executable, so
# "./install_mac.sh" would say "Permission denied"; you can also drag the file into the window after "bash "):
#   bash ~/Downloads/install_mac.sh
# To search another folder:
#   bash install_mac.sh /path/to/folder

set -eo pipefail

APP_NAME="Vid-Ripper"
# the zip name starts with this; the GitHub build fills in both from productName in tauri.conf.json
ZIP_PREFIX="Vid-Ripper"
DEST="/Applications"
SRC_DIR="${1:-$HOME/Downloads}"

if [ ! -d "$SRC_DIR" ]; then
    echo "No such folder: $SRC_DIR"
    exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# Candidates: an unpacked .app, the Mac dmg, the Mac zip, or a GitHub artifact zip (with the Mac zip inside)
cands=()
while IFS= read -r -d '' f; do cands+=("$f"); done < <(
    find "$SRC_DIR" -maxdepth 3 \( \
        \( -type d -name "$APP_NAME.app" \) -o \
        \( -type f -name "$ZIP_PREFIX-[0-9]*-Mac.zip" \) -o \
        \( -type f -name "$ZIP_PREFIX-[0-9]*-Mac.dmg" \) -o \
        \( -type f -name "$ZIP_PREFIX-macOS*.zip" \) \
    \) -not -path '*/__MACOSX/*' -print0 2>/dev/null)

TARGET="$DEST/$APP_NAME.app"
SUDO=""
if [ ! -w "$DEST" ]; then
    SUDO="sudo"
fi

if [ ${#cands[@]} -eq 0 ]; then
    # no downloaded package, but the app is installed: removing the quarantine flag is enough
    if [ -d "$TARGET" ]; then
        echo "The app is already in Applications, removing the quarantine flag..."
        $SUDO xattr -cr "$TARGET"
        echo "Done: $TARGET"
        open "$TARGET"
        exit 0
    fi
    echo "Cannot find $APP_NAME in: $SRC_DIR"
    echo "Download $ZIP_PREFIX-...-Mac.dmg or -Mac.zip from the GitHub Releases page and run this again."
    exit 1
fi

# The newest (by modification time)
SRC="$(ls -td -- "${cands[@]}" | head -1)"
echo "Source: $SRC"

case "$(basename "$SRC")" in
    *.app) APP_SRC="$SRC" ;;
    *-macOS*.zip)
        # artifact zip: unpack it, the Mac zip is inside
        ditto -x -k "$SRC" "$TMP/outer"
        inner="$(find "$TMP/outer" -name "$ZIP_PREFIX-[0-9]*-Mac.zip" -type f | head -1)"
        if [ -z "$inner" ]; then echo "The artifact zip has no Mac zip."; exit 1; fi
        ditto -x -k "$inner" "$TMP/app"
        APP_SRC="$TMP/app/$APP_NAME.app" ;;
    *.zip)
        ditto -x -k "$SRC" "$TMP/app"
        APP_SRC="$TMP/app/$APP_NAME.app" ;;
    *.dmg)
        # attach the dmg read-only, without showing it in Finder, and copy the app out
        # (newer macOS marks this as deprecated, but older ones do not have "diskutil image" yet)
        hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$TMP/dmg" "$SRC" >/dev/null 2>&1 \
            || { echo "Could not open the dmg: $SRC"; exit 1; }
        trap 'hdiutil detach -quiet "$TMP/dmg" 2>/dev/null; rm -rf "$TMP"' EXIT
        ditto "$TMP/dmg/$APP_NAME.app" "$TMP/app/$APP_NAME.app"
        hdiutil detach -quiet "$TMP/dmg"
        APP_SRC="$TMP/app/$APP_NAME.app" ;;
esac

if [ ! -d "$APP_SRC" ]; then
    echo "Could not unpack the app."
    exit 1
fi

# Quit the app if it is running
# (the process is named "vid-ripper", so ask by the application name)
if [ "$(osascript -e "application \"$APP_NAME\" is running" 2>/dev/null)" = "true" ]; then
    echo "$APP_NAME is running, quitting it..."
    osascript -e "quit app \"$APP_NAME\"" >/dev/null 2>&1 || true
    sleep 2
fi

if [ -n "$SUDO" ]; then
    echo "Your password is needed to write to Applications."
fi

if [ -d "$TARGET" ]; then
    echo "Replacing the old version..."
    $SUDO rm -rf "$TARGET"
fi

$SUDO ditto "$APP_SRC" "$TARGET"
$SUDO xattr -cr "$TARGET"

echo "Done: $TARGET"
open "$TARGET"
