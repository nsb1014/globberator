#!/usr/bin/env bash
# Phase 9 clean Linux package smoke test.
# Usage: rust/tools/phase9_package_smoke.sh ARCHIVE.tar.gz WORK_DIR
#
# Extracts the candidate Linux archive into a fresh directory with spaces in its
# path outside the checkout, strips developer environment variables (`env -i`),
# and exercises library discovery, CLI/MCP parity, blank construction, literal-dot
# `apply` editing, project-local parts, animated export, and offline HTML preview.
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

echo "== 1. Version & library discovery =="
"${RUN[@]}" "$APP" --version
"${RUN[@]}" "$APP" search hoof > search.json
grep -q '"foot_hoof"' search.json

echo "== 2. Blank construction & literal-dot apply workflow =="
"${RUN[@]}" "$APP" new --name "Blank Smoke" --out "blank smoke.json" > blank_new.json
grep -q '"template": "blank"' blank_new.json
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

echo "== 4. Animated export, audit & offline preview =="
"${RUN[@]}" "$APP" new --name Scout --template quadruped --out "scout model.json" > /dev/null
"${RUN[@]}" "$APP" animations list "scout model.json" > animations.json
grep -q 'pawed_quadruped' animations.json
"${RUN[@]}" "$APP" build "scout model.json" --out "game out" --lods 6000,3000 --clips idle,walk > build.json
test -s "game out/scout.glb"
"${RUN[@]}" "$APP" motion audit "game out/scout.glb" --clips walk > audit.json
grep -q '"clean": true' audit.json
"${RUN[@]}" "$APP" preview "game out/scout.glb" --out "offline preview.html" > preview.json
python3 "$ROOT/rust/tools/test_preview.py" "$VIEWER" "game out/scout.glb" "offline preview.html"

echo "== 5. CLI / MCP parity (tools/list + new + preview) =="
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' \
  "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"new\",\"arguments\":{\"out\":\"$PROJ/mcp blank.json\"}}}" \
  "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"preview\",\"arguments\":{\"glb\":\"$PROJ/game out/scout.glb\",\"out\":\"$PROJ/mcp preview.html\"}}}" \
  | "${RUN[@]}" "$APP" mcp > mcp.jsonl
grep -q '"preview"' mcp.jsonl
test -s "$PROJ/mcp blank.json"
python3 "$ROOT/rust/tools/test_preview.py" "$VIEWER" "game out/scout.glb" "$PROJ/mcp preview.html"

echo "PASS: clean Linux package smoke succeeded in paths with spaces and stripped env."
