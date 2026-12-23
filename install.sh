#!/usr/bin/env bash
# OxIDentity installer for Linux (x86_64 and arm64, so also a Raspberry Pi).
# Run it from the unzipped download or from the cloned repository:  bash install.sh
#   --no-packages  do not install system packages
#   --uninstall    remove OxIDentity; your designs are kept
#   -y             answer yes to every question
set -euo pipefail

cd "$(dirname "$0")"
YES=0 PACKAGES=1 UNINSTALL=0
for a in "$@"; do
  case "$a" in
    -y|--yes) YES=1 ;;
    --no-packages) PACKAGES=0 ;;
    --uninstall) UNINSTALL=1 ;;
    -h|--help) sed -n '2,6p' "$0"; exit 0 ;;
    *) echo "unknown option: $a" >&2; exit 2 ;;
  esac
done

case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in nl*) NL=1 ;; *) NL=0 ;; esac
t() { if [ "$NL" = 1 ]; then printf '%s\n' "$1"; else printf '%s\n' "$2"; fi; }
bold() { printf '\033[1m%s\033[0m\n' "$(t "$1" "$2")"; }
have() { command -v "$1" >/dev/null 2>&1; }
ask() {
  [ "$YES" = 1 ] && return 0
  local r
  read -r -p "$(t "$1 [J/n] " "$2 [Y/n] ")" r </dev/tty || return 1
  case "$r" in ''|[jJyY]*) return 0 ;; *) return 1 ;; esac
}
root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }

if [ "$(uname -s)" != Linux ]; then
  t "Dit script is voor Linux. Voor Windows is er install.ps1; op macOS: cargo run --release -p oxidentity" \
    "This script is for Linux. For Windows there is install.ps1; on macOS: cargo run --release -p oxidentity"
  exit 1
fi

DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN="$HOME/.local/bin"
DESKTOP="$DATA/applications/oxidentity.desktop"
ICON="$DATA/icons/hicolor/256x256/apps/oxidentity.png"
MIME="$DATA/mime/packages/oxidentity.xml"
CONFIG="${XDG_CONFIG_HOME:-$HOME/.config}/OxIDentity"
NFC=/etc/modprobe.d/oxidentity-nfc.conf

refresh() {
  if have update-mime-database && [ -d "$DATA/mime/packages" ]; then update-mime-database "$DATA/mime" >/dev/null 2>&1 || true; fi
  if have update-desktop-database; then update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true; fi
}

if [ "$UNINSTALL" = 1 ]; then
  bold "OxIDentity verwijderen" "Removing OxIDentity"
  rm -f "$BIN/oxidentity" "$BIN/oxidentity-cli" "$DESKTOP" "$ICON" "$MIME"
  refresh
  if [ -f "$NFC" ]; then root rm -f "$NFC"; fi
  # -y does not cover this: settings cannot be brought back.
  if [ "$YES" = 0 ] && [ -d "$CONFIG" ] && ask "Ook de instellingen verwijderen?" "Also remove the settings?"; then
    rm -rf "$CONFIG"
  fi
  t "Klaar. Uw ontwerpen zijn niet aangeraakt." "Done. Your designs have not been touched."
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

# --- system packages ----------------------------------------------------------
install_packages() {
  local p=() missing=()
  if have apt-get; then
    p=(pcscd libccid libpcsclite1 pcsc-tools cups-client libxkbcommon-x11-0 libgl1 xdg-desktop-portal)
    if [ "$BUILD" = 1 ]; then p+=(build-essential pkg-config libpcsclite-dev curl); fi
    for x in "${p[@]}"; do
      [ "$(dpkg-query -W -f='${db:Status-Status}' "$x" 2>/dev/null || true)" = installed ] || missing+=("$x")
    done
    [ ${#missing[@]} = 0 ] && return 0
    if ask "Pakketten installeren (wachtwoord nodig): ${missing[*]}?" "Install packages (needs your password): ${missing[*]}?"; then
      root apt-get update -q && root apt-get install -y "${missing[@]}"
    fi
  elif have dnf; then
    p=(pcsc-lite ccid pcsc-tools cups-client libxkbcommon-x11 mesa-libGL xdg-desktop-portal)
    if [ "$BUILD" = 1 ]; then p+=(gcc pkgconf pcsc-lite-devel curl); fi
    if ask "Pakketten installeren (wachtwoord nodig): ${p[*]}?" "Install packages (needs your password): ${p[*]}?"; then
      root dnf install -y "${p[@]}"
    fi
  elif have pacman; then
    p=(pcsclite ccid pcsc-tools cups libxkbcommon-x11 mesa xdg-desktop-portal)
    if [ "$BUILD" = 1 ]; then p+=(base-devel curl); fi
    if ask "Pakketten installeren (wachtwoord nodig): ${p[*]}?" "Install packages (needs your password): ${p[*]}?"; then
      root pacman -S --needed --noconfirm "${p[@]}"
    fi
  elif have zypper; then
    p=(pcsc-lite pcsc-ccid pcsc-tools cups-client libxkbcommon-x11-0 Mesa-libGL1 xdg-desktop-portal)
    if [ "$BUILD" = 1 ]; then p+=(gcc pkg-config pcsc-lite-devel curl); fi
    if ask "Pakketten installeren (wachtwoord nodig): ${p[*]}?" "Install packages (needs your password): ${p[*]}?"; then
      root zypper install -y "${p[@]}"
    fi
  else
    t "Onbekende pakketbeheerder. Nodig zijn: PC/SC (pcscd + ccid, voor coderen), pcsc-tools, CUPS-client, OpenGL en libxkbcommon-x11." \
      "Unknown package manager. Needed are: PC/SC (pcscd + ccid, for encoding), pcsc-tools, the CUPS client, OpenGL and libxkbcommon-x11."
  fi
}
if [ "$PACKAGES" = 1 ]; then
  install_packages
  if have systemctl && [ -d /run/systemd/system ]; then root systemctl enable --now pcscd.socket >/dev/null 2>&1 || true; fi
  # The kernel claims readers such as the ACR122U, which hides them from PC/SC.
  if [ ! -f "$NFC" ] && have modinfo && modinfo pn533_usb >/dev/null 2>&1 &&
    ask "Kaartlezers zoals de ACR122U vrijhouden voor OxIDentity?" "Keep card readers such as the ACR122U free for OxIDentity?"; then
    echo "blacklist pn533_usb" | root tee "$NFC" >/dev/null
    root modprobe -r pn533_usb 2>/dev/null || true
  fi
fi

# --- build --------------------------------------------------------------------
if [ "$BUILD" = 1 ]; then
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

# --- install ------------------------------------------------------------------
mkdir -p "$BIN" "$(dirname "$DESKTOP")" "$(dirname "$ICON")" "$(dirname "$MIME")"
install -m 755 "$FROM/oxidentity" "$FROM/oxidentity-cli" "$BIN/"
if ! "$BIN/oxidentity-cli" --help >/dev/null; then
  t "Deze kant-en-klare versie start niet op dit systeem. Bouw hem zelf: download de broncode en start daar install.sh." \
    "This ready-made version does not start on this system. Build it yourself: download the source code and run install.sh there." >&2
  exit 1
fi
"$BIN/oxidentity" --write-icon "$ICON"
cat > "$MIME" <<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-oxidentity">
    <comment>OxIDentity design</comment>
    <comment xml:lang="nl">OxIDentity-ontwerp</comment>
    <icon name="oxidentity"/>
    <glob pattern="*.roest"/>
  </mime-type>
</mime-info>
XML
cat > "$DESKTOP" <<EOF
[Desktop Entry]
Type=Application
Name=OxIDentity
Comment=Design, print and encode ID cards
Comment[nl]=Pasjes ontwerpen, printen en coderen
Exec="$BIN/oxidentity" %f
Icon=oxidentity
Terminal=false
Categories=Graphics;Office;
MimeType=application/x-oxidentity;
StartupWMClass=oxidentity
EOF
refresh

bold "Klaar. OxIDentity staat in uw programmamenu." "Done. OxIDentity is in your application menu."
t "Printer: installeer ook de Linux-driver van de fabrikant." "Printer: also install the manufacturer's Linux driver."
case ":$PATH:" in
  *":$BIN:"*) ;;
  *) t "Voor oxidentity-cli in een terminal: open een nieuw venster, of zet $BIN in uw PATH." \
       "To use oxidentity-cli in a terminal: open a new window, or add $BIN to your PATH." ;;
esac
