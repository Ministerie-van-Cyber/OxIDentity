#!/usr/bin/env bash
# OxIDentity installer for macOS (Apple Silicon and Intel).
# Run it from the unzipped download or from the cloned repository:  bash install-mac.sh
#   --uninstall    remove OxIDentity; your designs are kept
#   -y             answer yes to every question
set -euo pipefail

cd "$(dirname "$0")"
YES=0 UNINSTALL=0
for a in "$@"; do
  case "$a" in
    -y|--yes) YES=1 ;;
    --uninstall) UNINSTALL=1 ;;
    -h|--help) sed -n '2,5p' "$0"; exit 0 ;;
    *) echo "unknown option: $a" >&2; exit 2 ;;
  esac
done

# Dutch when the system is in Dutch, otherwise English.
LOC="${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}"
if [ -z "$LOC" ] && command -v defaults >/dev/null 2>&1; then
  LOC="$(defaults read -g AppleLocale 2>/dev/null || true)"
fi
case "$LOC" in nl*) NL=1 ;; *) NL=0 ;; esac
t() { if [ "$NL" = 1 ]; then printf '%s\n' "$1"; else printf '%s\n' "$2"; fi; }
bold() { printf '\033[1m%s\033[0m\n' "$(t "$1" "$2")"; }
have() { command -v "$1" >/dev/null 2>&1; }
ask() {
  [ "$YES" = 1 ] && return 0
  local r
  read -r -p "$(t "$1 [J/n] " "$2 [Y/n] ")" r </dev/tty || return 1
  case "$r" in ''|[jJyY]*) return 0 ;; *) return 1 ;; esac
}

if [ "$(uname -s)" != Darwin ]; then
  t "Dit script is voor macOS. Op Linux: bash install.sh. Op Windows: install.ps1." \
    "This script is for macOS. On Linux use install.sh, on Windows install.ps1."
  exit 1
fi

# A writable /Applications (usual for an admin account) keeps it alongside other
# apps; otherwise install it just for this user.
if [ -w /Applications ]; then APPDIR=/Applications; else APPDIR="$HOME/Applications"; fi
APP="$APPDIR/OxIDentity.app"
EXE="$APP/Contents/MacOS/oxidentity"
BIN="$HOME/.local/bin"
CONFIG="$HOME/Library/Application Support/OxIDentity"
BUNDLE_ID="com.github.tahtk3v.oxidentity"
UTI="$BUNDLE_ID.roest"
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/LaunchServices.framework/Versions/A/Support/lsregister

if [ "$UNINSTALL" = 1 ]; then
  bold "OxIDentity verwijderen" "Removing OxIDentity"
  rm -rf "/Applications/OxIDentity.app" "$HOME/Applications/OxIDentity.app"
  rm -f "$BIN/oxidentity-cli"
  [ -x "$LSREGISTER" ] && "$LSREGISTER" -u "$APP" >/dev/null 2>&1 || true
  # -y does not cover this: settings cannot be brought back.
  if [ "$YES" = 0 ] && [ -d "$CONFIG" ] && ask "Ook de instellingen verwijderen?" "Also remove the settings?"; then
    rm -rf "$CONFIG"
  fi
  t "Klaar. Uw ontwerpen in ~/Documents/OxIDentity zijn niet aangeraakt." \
    "Done. Your designs in ~/Documents/OxIDentity have not been touched."
  exit 0
fi

bold "OxIDentity installeren" "Installing OxIDentity"
if [ -f oxidentity ] && [ -f oxidentity-cli ]; then
  FROM=. BUILD=0
elif [ -f Cargo.toml ] && [ -d crates/app ]; then
  FROM=target/release BUILD=1
else
  t "Zet dit script in de map met oxidentity en oxidentity-cli, of in de broncode." \
    "Put this script in the folder with oxidentity and oxidentity-cli, or in the source code." >&2
  exit 1
fi

VERSION=0.1.0
if [ -f Cargo.toml ]; then
  v="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
  [ -n "$v" ] && VERSION="$v"
fi

# --- build --------------------------------------------------------------------
if [ "$BUILD" = 1 ]; then
  # The compiler and linker come with the Xcode command line tools.
  if ! xcode-select -p >/dev/null 2>&1; then
    t "De Xcode command line tools zijn nodig om te bouwen." "The Xcode command line tools are needed to build."
    if ask "Nu installeren (opent een venster van Apple)?" "Install them now (opens an Apple dialog)?"; then
      xcode-select --install || true
      t "Rond de installatie af en start dit script daarna opnieuw." \
        "Finish that installation, then run this script again."
      exit 1
    else
      exit 1
    fi
  fi
  if ! have cargo && [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi
  if ! have cargo; then
    if ask "Rust is nodig om te bouwen. Installeren via https://rustup.rs?" "Rust is needed to build. Install it from https://rustup.rs?"; then
      curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
      . "$HOME/.cargo/env"
    else
      exit 1
    fi
  fi
  bold "Bouwen; de eerste keer duurt dat enkele minuten…" "Building; the first time takes a few minutes…"
  cargo build --release --locked -p oxidentity
fi

# --- the .app bundle ----------------------------------------------------------
bold "App samenstellen" "Assembling the app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$BIN"
install -m 755 "$FROM/oxidentity" "$EXE"
install -m 755 "$FROM/oxidentity-cli" "$BIN/oxidentity-cli"

if ! "$BIN/oxidentity-cli" --help >/dev/null 2>&1; then
  t "Deze kant-en-klare versie start niet op dit systeem. Bouw hem zelf: download de broncode en start daar install-mac.sh." \
    "This ready-made version does not start on this system. Build it yourself: download the source code and run install-mac.sh there." >&2
  rm -rf "$APP"; exit 1
fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>OxIDentity</string>
  <key>CFBundleDisplayName</key><string>OxIDentity</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleExecutable</key><string>oxidentity</string>
  <key>CFBundleIconFile</key><string>oxidentity</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>OxIDentity design</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Owner</string>
      <key>LSItemContentTypes</key><array><string>$UTI</string></array>
    </dict>
  </array>
  <key>UTExportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key><string>$UTI</string>
      <key>UTTypeDescription</key><string>OxIDentity design</string>
      <key>UTTypeConformsTo</key><array><string>public.data</string></array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key><array><string>roest</string></array>
      </dict>
    </dict>
  </array>
</dict>
</plist>
PLIST

# --- icon (best effort; the app also sets its own icon at runtime) ------------
if have sips && have iconutil; then
  tmp="$(mktemp -d)"
  if "$EXE" --write-icon "$tmp/icon.png" >/dev/null 2>&1; then
    iset="$tmp/oxidentity.iconset"; mkdir -p "$iset"
    for s in 16 32 128 256; do
      sips -z "$s" "$s" "$tmp/icon.png" --out "$iset/icon_${s}x${s}.png" >/dev/null 2>&1 || true
      d=$((s * 2))
      sips -z "$d" "$d" "$tmp/icon.png" --out "$iset/icon_${s}x${s}@2x.png" >/dev/null 2>&1 || true
    done
    iconutil -c icns "$iset" -o "$APP/Contents/Resources/oxidentity.icns" >/dev/null 2>&1 || true
  fi
  rm -rf "$tmp"
fi

# Locally built binaries are not quarantined, but a downloaded app might be.
xattr -dr com.apple.quarantine "$APP" >/dev/null 2>&1 || true
# Register the app and its .roest file type with the Finder now.
[ -x "$LSREGISTER" ] && "$LSREGISTER" -f "$APP" >/dev/null 2>&1 || true

bold "Klaar. OxIDentity staat in $APPDIR." "Done. OxIDentity is in $APPDIR."
t "Printer: installeer ook de macOS-driver van de fabrikant." "Printer: also install the manufacturer's macOS driver."
case ":$PATH:" in
  *":$BIN:"*) ;;
  *) t "Voor oxidentity-cli in een terminal: open een nieuw venster, of zet $BIN in uw PATH." \
       "To use oxidentity-cli in a terminal: open a new window, or add $BIN to your PATH." ;;
esac
