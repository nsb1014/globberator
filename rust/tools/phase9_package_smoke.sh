#!/usr/bin/env bash
# Phase 9 clean Linux package smoke test.
# Usage: rust/tools/phase9_package_smoke.sh ARCHIVE.tar.gz WORK_DIR
#
# Extracts the candidate Linux archive into a fresh directory with spaces in its
# path outside the checkout, strips developer environment variables (`env -i`),
# and exercises library discovery, default/explicit blank, rejection of the
# removed quadruped starter (CLI and MCP), literal-dot `apply` editing,
# project-local parts, a blank-derived synthetic animated control, legacy
# four-legged showcase playback, offline HTML preview, and CLI/MCP parity.
set -euo pipefail
ARCHIVE=$(realpath "$1")
WORK=$2
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
if [ -e "$WORK" ] && [ -n "$(ls -A "$WORK")" ]; then
  echo "choose a new or empty WORK_DIR: $WORK" >&2
  exit 2
fi

EXTRACT="$WORK/extracted package dir"
PROJ="$WORK/clean project dir"
mkdir -p "$EXTRACT" "$PROJ" "$WORK/home"
tar xf "$ARCHIVE" -C "$EXTRACT"

PKG_DIR=$(find "$EXTRACT" -mindepth 1 -maxdepth 1 -type d | head -n 1)
APP="$PKG_DIR/globberator"
VIEWER="$PKG_DIR/viewer.html"
test -x "$APP"
test -f "$VIEWER"
test -d "$PKG_DIR/library/parts"
test -f "$PKG_DIR/AGENTS.md"
test -f "$PKG_DIR/LICENSE"

# Ensure private assets, benchmark runs, and unexpected example files are excluded from the archive.
for banned in docs/benchmarks work .globberator; do
  if [ -e "$PKG_DIR/$banned" ]; then
    echo "FAIL: banned path present in archive: $banned" >&2
    exit 1
  fi
done
python3 - "$PKG_DIR" <<'PY'
from pathlib import Path
import sys
pkg = Path(sys.argv[1])
found = sorted(p.relative_to(pkg).as_posix() for p in (pkg / "examples").rglob("*") if p.is_file())
expected = [
    "examples/beagle/recipe.json",
    "examples/beagle/study.json",
    "examples/moth/recipe.json",
    "examples/moth/study.json",
    "examples/ray/recipe.json",
    "examples/ray/study.json",
]
if found != expected:
    raise SystemExit(f"Unexpected examples inventory: {found} != {expected}")
PY

# Run every CLI and MCP check with no developer env vars from outside the checkout.
RUN=(env -i PATH=/usr/bin:/bin HOME="$WORK/home")
cd "$PROJ"

echo "== 1. Version, help text & library discovery =="
"${RUN[@]}" "$APP" --version
"${RUN[@]}" "$APP" help > help.txt
grep -q 'new --out RECIPE.json \[--name NAME\] \[--template blank\]' help.txt
grep -q 'migrate RECIPE --to 1|2 --out NEW.json' help.txt
if grep -q 'quadruped includes' help.txt; then
  echo "FAIL: stale quadruped starter wording found in packaged help" >&2
  exit 1
fi
"${RUN[@]}" "$APP" search hoof > search.json
grep -q '"foot_hoof"' search.json

echo "== 2. Default & explicit blank, removed quadruped rejection, and literal-dot apply =="
"${RUN[@]}" "$APP" new --name "Blank Smoke" --out "blank smoke.json" > blank_new.json
"${RUN[@]}" "$APP" new --name "Blank Smoke" --template blank --out "blank explicit.json" > blank_explicit.json
grep -q '"template": "blank"' blank_new.json
cmp "blank smoke.json" "blank explicit.json"
if "${RUN[@]}" "$APP" new --template quadruped --out "removed quad.json" 2>quad_err.json >/dev/null; then
  echo "FAIL: removed quadruped starter should have failed" >&2
  exit 1
fi
grep -q 'new --template blank' quad_err.json
test ! -e "removed quad.json"

python3 - <<'PY'
import json
r = json.load(open("blank smoke.json"))
r["motion"] = {"include": ["bob"], "clips": {"bob": {"tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [1, 0, 0, 0]]}, "length": 1.0, "loop": True}}}
json.dump(r, open("blank_tracks.json", "w"))
json.dump([{"op": "set", "path": "/motion/clips/bob/tracks/bone:pelvis.translation", "value": [[0, 0, 0, 0], [0.5, 0, 0.05, 0], [1, 0, 0, 0]]}], open("good_op.json", "w"))
json.dump([{"op": "set", "path": "motion.clips.bob.tracks.bone:pelvis.translation", "value": [[0, 0, 0, 0], [1, 0, 0, 0]]}], open("bad_op.json", "w"))
PY
"${RUN[@]}" "$APP" apply blank_tracks.json good_op.json --out blank_edited.json > apply_good.json
grep -q '"/motion/clips/bob/tracks/bone:pelvis.translation"' apply_good.json
if "${RUN[@]}" "$APP" apply blank_tracks.json bad_op.json --out blank_bad.json 2>bad_err.json >/dev/null; then
  echo "FAIL: unescaped dot-path should have been rejected" >&2
  exit 1
fi
grep -q '/motion/clips/bob/tracks/bone:pelvis.translation' bad_err.json

echo "== 3. Project-local part preset derive & apply =="
"${RUN[@]}" "$APP" preset derive part unicorn_spiral_horn --project "my proj" --out "local horn.json" > /dev/null
"${RUN[@]}" "$APP" preset apply blank_edited.json "local horn.json" --uid horn --out blank_with_horn.json > /dev/null

echo "== 4. Blank-derived synthetic animated export, legacy four-legged showcase check & offline preview =="
python3 - <<'PY'
import json
r = json.load(open("blank smoke.json"))
r["name"] = "SynthSwimmer"
r["spine"].insert(1, {"id": "mid", "y": 0.63, "z": 0.0, "w": 0.16, "h": 0.18})
r["rig"]["spine"].insert(1, {"name": "bend", "station": "mid"})
r["motion"] = {"locomotion": "axial_lateral", "include": ["swim"]}
r["expectations"] = {"clips": ["swim"]}
json.dump(r, open("synth swimmer.json", "w"), indent=2)
PY
"${RUN[@]}" "$APP" build "synth swimmer.json" --out "game out" --lods 6000,3000 --clips swim > build.json
test -s "game out/synthswimmer.glb"
"${RUN[@]}" "$APP" motion audit "game out/synthswimmer.glb" --clips swim > audit.json
grep -q '"clean": true' audit.json
"${RUN[@]}" "$APP" preview "game out/synthswimmer.glb" --out "offline preview.html" > preview.json
python3 "$ROOT/rust/tools/test_preview.py" "$VIEWER" "game out/synthswimmer.glb" "offline preview.html"

# Retain legacy four-legged coverage via opt-in Beagle showcase bundled in examples/.
"${RUN[@]}" "$APP" animations list "$PKG_DIR/examples/beagle/recipe.json" > beagle_anims.json
grep -q 'pawed_quadruped' beagle_anims.json
"${RUN[@]}" "$APP" build "$PKG_DIR/examples/beagle/recipe.json" --out "beagle out" --lods 6000 --clips walk > /dev/null
"${RUN[@]}" "$APP" motion audit "beagle out/beagle.glb" --clips walk > beagle_audit.json
grep -q '"clean": true' beagle_audit.json

echo "== 5. CLI / MCP parity (tools/list + blank new + removed quadruped rejection + preview) =="
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' \
  "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"new\",\"arguments\":{\"out\":\"$PROJ/mcp blank.json\"}}}" \
  "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"new\",\"arguments\":{\"out\":\"$PROJ/mcp quad.json\",\"template\":\"quadruped\"}}}" \
  "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"preview\",\"arguments\":{\"glb\":\"$PROJ/game out/synthswimmer.glb\",\"out\":\"$PROJ/mcp preview.html\"}}}" \
  | "${RUN[@]}" "$APP" mcp > mcp.jsonl
python3 - "$PROJ" <<'PY'
import json, sys
from pathlib import Path
proj = Path(sys.argv[1])
rows = [json.loads(l) for l in open("mcp.jsonl") if l.strip()]
assert len(rows) == 4
assert any(t["name"] == "preview" for t in rows[0]["result"]["tools"])
assert rows[1]["result"]["isError"] is False and (proj / "mcp blank.json").is_file()
assert rows[2]["result"]["isError"] is True and "new --template blank" in rows[2]["result"]["content"][0]["text"]
assert not (proj / "mcp quad.json").exists()
assert rows[3]["result"]["isError"] is False
PY
python3 "$ROOT/rust/tools/test_preview.py" "$VIEWER" "game out/synthswimmer.glb" "$PROJ/mcp preview.html"

echo "PASS: clean Linux package smoke succeeded in paths with spaces and stripped env."
