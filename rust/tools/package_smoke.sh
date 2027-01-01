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

app help > help.txt
app help try > try-help.txt
grep -q "try" try-help.txt
app describe --field limbs.surface > surface.txt
grep -q "independent" surface.txt
app skills > skills.json
app skills globberator-animate > skill.json
python3 - "$PKG" <<'SKILL'
import json, pathlib, sys
root = pathlib.Path(sys.argv[1]).resolve() / "plugins/globberator/skills"
entries = json.load(open("skills.json"))["skills"]
assert {s["name"] for s in entries} == {"globberator-shape", "globberator-rig", "globberator-animate", "globberator-match-reference", "globberator-review-fix"}
for s in entries:
    assert "content" not in s and s["description"]
    assert pathlib.Path(s["path"]).resolve() == root / s["name"] / "SKILL.md"
one = json.load(open("skill.json"))["skill"]
assert one["content"] == (root / "globberator-animate/SKILL.md").read_text()
SKILL
app new --template blank --name Control --out base.json > /dev/null
cat > ops.json <<'J'
[
 {"op":"set","path":"motion","value":{"clips":{"bend":{"length":1,"loop":true,"ground":false,"tracks":{"bone:chest.rotation":[[0,0,0,0],[0.5,0,8,0],[1,0,0,0]]}}}}},
 {"op":"set","path":"rig.constraints","value":{"chest":{"type":"hinge","axis":[0,1,0],"min":-10,"max":10}}}
]
J
app motion list base.json | python3 -c 'import json,sys; assert not json.load(sys.stdin)["available"]'
app try base.json ops.json --views side > try.json
RECIPE=$(python3 -c 'import json; print(json.load(open("try.json"))["recipe"])')
app motion list "$RECIPE" | python3 -c 'import json, sys; assert json.load(sys.stdin)["available"] == ["bend"]'
app build "$RECIPE" --out game --lods 6000,3000 > /dev/null
app motion audit game/control.glb > audit.json
python3 -c 'import json; v=json.load(open("audit.json")); assert "findings" not in v and "counts" not in v and not v.get("unmeasuredSupportClips") and not v.get("unmeasuredRecipeChains") and "clean" not in v'
app preview game/control.glb --out review.html > /dev/null
python3 "$TOOLS/test_preview.py" "$PKG/viewer.html" game/control.glb review.html
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"motion","arguments":{"action":"list","recipe":"base.json"}}}' \
  | app mcp | python3 -c 'import json, sys; assert not json.loads(sys.stdin.readline())["result"]["isError"]'
echo "package runs: $PKG"
