#!/bin/bash
set -euo pipefail

if [[ $# != 3 ]]; then
    echo "Usage: $0 <zackig binary> <release version> <output.dmg>" >&2
    exit 2
fi

binary=$1
# Bundle versions contain only the numeric core of the release version.
version=${2%%[-+]*}
output=$3
if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Invalid release version: $2" >&2
    exit 2
fi

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
work_dir=$(mktemp -d "${TMPDIR:-/tmp}/zackig-dmg.XXXXXXXX")
trap 'rm -rf -- "$work_dir"' EXIT
volume="$work_dir/volume"
app="$volume/Zackig.app"
plist="$app/Contents/Info.plist"

mkdir -p "$app/Contents/MacOS"
install -m 755 "$binary" "$app/Contents/MacOS/zackig"
cp "$script_dir/Info.plist" "$plist"
plutil -insert CFBundleShortVersionString -string "$version" "$plist"
plutil -insert CFBundleVersion -string "$version" "$plist"
codesign --force --sign - "$app"
ln -s /Applications "$volume/Applications"

hdiutil create -srcfolder "$volume" -volname Zackig -fs HFS+ -format UDZO "$output"
