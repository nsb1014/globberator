#!/usr/bin/env bash
# Run a packaged Linux release from outside the checkout, with no developer settings.
# Usage: rust/tools/package_smoke.sh ARCHIVE.tar.gz NEW_DIR
set -euo pipefail
ARCHIVE=$(realpath "$1")
TOOLS=$(cd "$(dirname "$0")" && pwd)
mkdir "$2"
WORK=$(cd "$2" && pwd)
mkdir "$WORK/a package" "$WORK/a project" "$WORK/home"
tar xf "$ARCHIVE" -C "$WORK/a package"
PKG=$(find "$WORK/a package" -mindepth 1 -maxdepth 1 -type d)
for f in globberator viewer.html AGENTS.md LICENSE; do test -f "$PKG/$f"; done
app() { env -i PATH=/usr/bin:/bin HOME="$WORK/home" "$PKG/globberator" "$@"; }
cd "$WORK/a project"

app guide start | grep -q "Build a creature"
app new --template blank --name Swimmer --out base.json > /dev/null
cat > ops.json <<'J'
[{"op": "set", "path": "motion", "value": {"locomotion": "axial_lateral", "include": ["swim"]}}]
J
app try base.json ops.json --views side > try.json
RECIPE=$(python3 -c 'import json; print(json.load(open("try.json"))["recipe"])')
app motion list "$RECIPE" | python3 -c 'import json, sys; assert "swim" in json.load(sys.stdin)["available"]'
app build "$RECIPE" --out game --lods 6000,3000 > /dev/null
app motion audit game/swimmer.glb | grep -q '"clean": true'
app preview game/swimmer.glb --out review.html > /dev/null
python3 "$TOOLS/test_preview.py" "$PKG/viewer.html" game/swimmer.glb review.html
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"motion","arguments":{"action":"list","recipe":"base.json"}}}' \
  | app mcp | python3 -c 'import json, sys; assert not json.loads(sys.stdin.readline())["result"]["isError"]'
echo "package runs: $PKG"
