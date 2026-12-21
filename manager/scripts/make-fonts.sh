#!/usr/bin/env bash
# Makes the static Nunito Sans fonts the UI uses from the upstream variable
# font, pinned to a google/fonts commit. Needs uv for fonttools.
set -euo pipefail

commit=8b0a1d0f5983c89bc2b93f1b5fb55f9e252744b5
url="https://raw.githubusercontent.com/google/fonts/$commit/ofl/nunitosans/NunitoSans%5BYTLC,opsz,wdth,wght%5D.ttf"
fonts="$(dirname "$0")/../fonts"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL -o "$work/NunitoSans.ttf" "$url"

# Usage: instance <family> <file> <axis=value>...
instance() {
    local family="$1" output="$2"
    shift 2
    uvx --from fonttools fonttools varLib.instancer -q \
        -o "$work/$output" "$work/NunitoSans.ttf" "$@"
    uvx --from fonttools python -I -c '
import sys
from fontTools.ttLib import TTFont

source, family, output = sys.argv[1:]
font = TTFont(source)
names = font["name"]
for name_id in (16, 17, 25):
    names.removeNames(nameID=name_id)
postscript = family.replace(" ", "") + "-Regular"
for name_id, value in ((1, family), (2, "Regular"), (3, postscript),
                       (4, family), (6, postscript)):
    names.setName(value, name_id, 3, 1, 0x409)
    names.setName(value, name_id, 1, 0, 0)
font["OS/2"].usWeightClass = 400
font.save(output)
' "$work/$output" "$family" "$fonts/$output"
}

# The mockup's body text, its bold, and the condensed bold for titles.
# Each is its own family, so the UI picks one by name alone: Slint embeds
# one face per family.
instance "Nunito Sans" NunitoSans-Regular.ttf wght=400 wdth=100 opsz=12 YTLC=540
instance "Nunito Sans Bold" NunitoSans-Bold.ttf wght=700 wdth=100 opsz=12 YTLC=540
instance "Nunito Sans Title" NunitoSans-Title.ttf wght=782 wdth=85 opsz=12 YTLC=540
