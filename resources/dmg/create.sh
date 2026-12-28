#!/bin/bash
# Makes the DMG, with the animated install window.
#
#     resources/dmg/create.sh path/to/rustynotes.app out.dmg
#
# Needs create-dmg (brew install create-dmg). render.py draws the background
# around these icon positions, so change them in both places.
set -euo pipefail

create-dmg \
  --volname "RustyNotes" \
  --background "$(dirname "$0")/background.png" \
  --window-pos 200 120 \
  --window-size 600 400 \
  --icon-size 100 \
  --icon "rustynotes.app" 150 200 \
  --app-drop-link 450 200 \
  --no-internet-enable \
  "$2" \
  "$1"
