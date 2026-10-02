#!/usr/bin/env bash
# The app icon, "Maison étincelle": a white house on black with a spark
# inside it (the home, the life in it, the assistant). One drawing,
# rendered for every place an icon shows: the desktop and mobile app
# (`tauri icon`, into src-tauri/icons) and the browser tab (front/public).
# Change a colour here and run it again; the SVG sources it writes are
# kept in src-tauri/icons/source.
#
#     scripts/app-icon.sh      # needs rsvg-convert (brew install librsvg)
set -euo pipefail

GROUND='#0A0A0A'
HOUSE='#FAFAFA'
SPARK='#D97706' # amber, the owner's choice of 2 Oct 2026 ("for now")

ROOT=$(cd "$(dirname "$0")/.." && pwd)
SRC="$ROOT/src-tauri/icons/source"
PUBLIC="$ROOT/front/public"
mkdir -p "$SRC"

# The house and the spark, on a 1024 grid.
drawing() {
  cat <<EOF
  <path d="M512 242 L776 464 V754 Q776 782 748 782 H276 Q248 782 248 754 V464 Z" fill="$HOUSE" stroke="$HOUSE" stroke-width="40" stroke-linejoin="round"/>
  <path d="M512 420 Q530 542 652 560 Q530 578 512 700 Q494 578 372 560 Q494 542 512 420 Z" fill="$SPARK"/>
EOF
}

# Full size with rounded corners: the browser tab.
{
  echo '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">'
  echo "  <rect width=\"1024\" height=\"1024\" rx=\"228\" fill=\"$GROUND\"/>"
  drawing
  echo '</svg>'
} >"$SRC/rounded.svg"

# Square: iOS rounds a home-screen icon itself.
{
  echo '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">'
  echo "  <rect width=\"1024\" height=\"1024\" fill=\"$GROUND\"/>"
  drawing
  echo '</svg>'
} >"$SRC/square.svg"

# The macOS grid: the rounded square at 824 of 1024, transparent around,
# so it sits at the size of the other Dock icons. The app's other
# platforms take it too; iOS fills the margin with the ground colour.
{
  echo '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">'
  echo '<g transform="translate(100 100) scale(0.8046875)">'
  echo "  <rect width=\"1024\" height=\"1024\" rx=\"228\" fill=\"$GROUND\"/>"
  drawing
  echo '</g>'
  echo '</svg>'
} >"$SRC/app.svg"

cd "$ROOT"
bunx tauri icon "$SRC/app.svg" --ios-color "$GROUND"

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
bunx tauri icon "$SRC/rounded.svg" -o "$TMP" >/dev/null
cp "$TMP/icon.ico" "$PUBLIC/favicon.ico"
rsvg-convert -w 64 -h 64 "$SRC/rounded.svg" -o "$PUBLIC/favicon.png"
rsvg-convert -w 180 -h 180 "$SRC/square.svg" -o "$PUBLIC/apple-touch-icon.png"
echo "icons written: src-tauri/icons, front/public"
