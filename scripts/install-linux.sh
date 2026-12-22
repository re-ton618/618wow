#!/bin/sh
# Installs 618wow for this user from the newest GitHub Release, or
# updates it (the app also updates itself once installed):
#
#   curl -fsSL https://raw.githubusercontent.com/re-ton618/618wow/main/scripts/install-linux.sh | sh
#
# Puts the app in ~/.local/opt/618wow, links ~/.local/bin/618wow, and
# adds its launcher entry and icon. No root needed, except to install GTK 4
# when the system lacks it.
#
#   VERSION=1.5.2 sh install-linux.sh    a given release (default: the newest)
#   sh install-linux.sh --uninstall      removes the app (keeps your settings
#                                        in ~/.local/share/com.wow618.app)

set -eu

repo="re-ton618/618wow"
id="com.wow618.app"
name="618wow"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
opt="$HOME/.local/opt"
bin="$HOME/.local/bin"
app="$opt/$name"
entry="$data/applications/$id.desktop"
icon="$data/icons/hicolor/256x256/apps/$id.png"
metainfo="$data/metainfo/$id.metainfo.xml"

say() { printf '%s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

refresh() {
  command -v update-desktop-database >/dev/null 2>&1 &&
    update-desktop-database -q "$data/applications" 2>/dev/null || true
  command -v gtk-update-icon-cache >/dev/null 2>&1 &&
    gtk-update-icon-cache -q -t "$data/icons/hicolor" 2>/dev/null || true
}

if [ "${1:-}" = "--uninstall" ]; then
  rm -rf "$app"
  rm -f "$bin/$name" "$entry" "$icon" "$metainfo"
  refresh
  say "618wow removed."
  exit 0
fi

[ "$(uname -s)" = Linux ] || fail "this installs the Linux app"
[ "$(uname -m)" = x86_64 ] || fail "releases are built for x86_64 only, not $(uname -m)"
command -v curl >/dev/null 2>&1 || fail "curl is needed"
command -v tar >/dev/null 2>&1 || fail "tar is needed"

# What the app runs on: GTK 4.14+.
has_lib() {
  ldconfig -p 2>/dev/null | grep -q "$1" ||
    ls /usr/lib/"$1"* /usr/lib64/"$1"* /usr/lib/*-linux-gnu/"$1"* >/dev/null 2>&1
}
if ! has_lib libgtk-4.so.1; then
  say "618wow needs libraries this system lacks: gtk4"
  . /etc/os-release 2>/dev/null || true
  case " ${ID:-} ${ID_LIKE:-} " in
    *" arch "*) say "Install it with: sudo pacman -S --needed gtk4" ;;
    *" debian "* | *" ubuntu "*) say "Install it with: sudo apt install libgtk-4-1" ;;
    *" fedora "* | *" rhel "*) say "Install it with: sudo dnf install gtk4" ;;
    *" suse "* | *" opensuse "*) say "Install it with: sudo zypper install gtk4" ;;
    *) say "Install GTK 4 (4.14 or later) with your package manager." ;;
  esac
  say "Then run this script again."
  exit 1
fi

# The release's archive: the smaller one where the release has it (since
# 1.5.3) and the system reads it, else the one the app updates from.
if [ -n "${VERSION:-}" ]; then
  version="${VERSION#v}"
else
  version=$(curl -fsSL "https://api.github.com/repos/$repo/releases/latest" |
    sed -n 's/.*"tag_name": *"v\{0,1\}\([^"]*\)".*/\1/p' | head -n1)
  [ -n "$version" ] || fail "could not find the newest release of $repo"
fi
archive="$name-$version-linux-x86_64.tar"
url="https://github.com/$repo/releases/download/v$version/$archive"
if command -v xz >/dev/null 2>&1 && curl -fsIL "$url.xz" >/dev/null 2>&1; then
  packed=xz
else
  packed=gz
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM
say "Downloading 618wow $version"
curl -fL --progress-bar -o "$tmp/$archive" "$url.$packed" ||
  fail "$url.$packed has no Linux build (releases before Linux support have none)"
case "$packed" in
  xz) xz -dc "$tmp/$archive" ;;
  gz) gzip -dc "$tmp/$archive" ;;
esac | tar -xf - -C "$tmp"
[ -x "$tmp/$name/$name" ] || fail "the archive holds no $name/$name"

# Replaced whole: nothing of an older version stays beside the new one.
mkdir -p "$opt" "$bin" "$data/applications" "$(dirname "$icon")" "$(dirname "$metainfo")"
rm -rf "$app.old"
[ -d "$app" ] && mv "$app" "$app.old"
mv "$tmp/$name" "$app"
rm -rf "$app.old"

ln -sf "$app/$name" "$bin/$name"
cp "$app/$id.png" "$icon"
[ -f "$app/$id.metainfo.xml" ] && cp "$app/$id.metainfo.xml" "$metainfo"
# Started by its full path: a launcher's PATH may lack ~/.local/bin.
sed -e "s|^Exec=.*|Exec=\"$app/$name\" %u|" \
    -e "s|^Name=.*|Name=618wow|" \
    -e "/^Name=/a GenericName=World of Warcraft addon manager\nComment=Manage World of Warcraft addons\nKeywords=wow;world-of-warcraft;addon;addons;curseforge;wago;tukui;wowinterface;" \
    "$app/$id.desktop" > "$entry"
refresh

say "618wow $version installed: open it from your launcher, or run $name."
case ":$PATH:" in
  *":$bin:"*) ;;
  *) say "(Add $bin to your PATH to run $name from a terminal.)" ;;
esac
