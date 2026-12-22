#!/usr/bin/env bash
# Phase 9 packaged agent-workflow replay, browser viewer check, and Phase 4
# reconstruction + non-overwriting recovery test.
# Usage: rust/tools/phase9_agent_workflow.sh ARCHIVE.tar.gz WORK_DIR
set -euo pipefail
ARCHIVE=$(realpath "$1")
WORK=$2
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
if [ -e "$WORK" ] && [ -n "$(ls -A "$WORK")" ]; then
  echo "choose a new or empty WORK_DIR: $WORK" >&2
  exit 2
fi

EXTRACT="$WORK/extracted pkg"
PROJ="$WORK/workflow project"
mkdir -p "$EXTRACT" "$PROJ" "$WORK/home"
tar xf "$ARCHIVE" -C "$EXTRACT"
PKG_DIR=$(find "$EXTRACT" -mindepth 1 -maxdepth 1 -type d | head -n 1)
APP="$PKG_DIR/globberator"
VIEWER="$PKG_DIR/viewer.html"
RUN=(env -i PATH=/usr/bin:/bin HOME="$WORK/home")
cd "$PROJ"

echo "== A. Archive checksum and inventory =="
ARCHIVE_SHA=$(sha256sum "$ARCHIVE" | awk '{print $1}')
ARCHIVE_COUNT=$(tar tzf "$ARCHIVE" | grep -v '/$' | wc -l)
echo "archive: $(basename "$ARCHIVE") sha256=$ARCHIVE_SHA files=$ARCHIVE_COUNT"

echo "== B. Packaged CLI vs MCP agent-review replay (diagnose -> edit -> compare -> undo, built from blank) =="
"${RUN[@]}" "$APP" new --template blank --out "blank_base.json" > /dev/null
python3 - <<'PY'
import json
r = json.load(open("blank_base.json"))
r["parts"] = [
    {"uid": "head", "part": "blob", "mirror": False, "mount": {"bind": ["r0", "r1", 1.0], "theta": 90, "depth": 0.2}, "params": {"offset": [0, 0.12, 0.08], "radii": [0.11, 0.11, 0.12]}},
    {"uid": "snout", "part": "blob", "mirror": False, "on": "head", "params": {"offset": [0, -0.02, 0.13], "radii": [0.065, 0.06, 0.11]}},
]
r["motion"] = {"include": ["bob"], "clips": {"bob": {"tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [1, 0, 0, 0]]}, "length": 1.0, "loop": True}}}
json.dump(r, open("ref.json", "w"), indent=2)
PY
mkdir -p refs
for v in side front; do
  "${RUN[@]}" "$APP" reference render "ref.json" --view "$v" --scale 400 --out refs --id "$v" > "refs/$v.src.json"
done
python3 - <<'PY'
import json
srcs = []
for v, holdout in (("side", False), ("front", True)):
    s = json.load(open(f"refs/{v}.src.json"))
    s["approved"] = True
    s["holdout"] = holdout
    srcs.append(s)
json.dump({"format": "globberator.references", "version": 1, "brief": "phase9 blank-derived workflow control", "sources": srcs}, open("refs/manifest.json", "w"))
PY
"${RUN[@]}" "$APP" reference lock refs/manifest.json --recipe ref.json --out refs.lock.json > /dev/null

# Seed both a silhouette fault (long snout radii.2 0.11 -> 0.18) and a dotted track edit.
# Normalize fault.json via a no-op apply so undo output can be compared byte-for-byte.
python3 - <<'PY'
import json
r = json.load(open("ref.json"))
next(p for p in r["parts"] if p["uid"] == "snout")["params"]["radii"] = [0.065, 0.06, 0.18]
json.dump(r, open("fault_raw.json", "w"))
json.dump([{"op": "set", "path": "/parts/1/params/radii/2", "value": 0.18}], open("norm_ops.json", "w"))
json.dump([
    {"op": "set", "path": "/parts/1/params/radii/2", "value": 0.11},
    {"op": "set", "path": "/motion/clips/bob/tracks/bone:pelvis.translation", "value": [[0, 0, 0, 0], [0.5, 0, 0.04, 0], [1, 0, 0, 0]]}
], open("fix_ops.json", "w"))
json.dump([
    {"op": "set", "path": "/parts/1/params/radii/2", "value": 0.18},
    {"op": "set", "path": "/motion/clips/bob/tracks/bone:pelvis.translation", "value": [[0, 0, 0, 0], [1, 0, 0, 0]]}
], open("undo_ops.json", "w"))
PY
"${RUN[@]}" "$APP" apply fault_raw.json norm_ops.json --out fault.json > /dev/null

# B1. Packaged CLI replay (4 tool calls: compare -> apply fix -> compare --against -> apply undo + compare)
T0=$(python3 -c 'import time; print(time.time())')
"${RUN[@]}" "$APP" reference compare fault.json --lock refs.lock.json --out cli_before > /dev/null
"${RUN[@]}" "$APP" apply fault.json fix_ops.json --out cli_fixed.json > cli_apply.json
"${RUN[@]}" "$APP" reference compare cli_fixed.json --lock refs.lock.json --out cli_after --against cli_before/comparison.json > /dev/null
"${RUN[@]}" "$APP" apply cli_fixed.json undo_ops.json --out cli_undone.json > /dev/null
"${RUN[@]}" "$APP" reference compare cli_undone.json --lock refs.lock.json --out cli_undo_cmp --against cli_after/comparison.json > /dev/null
CLI_SEC=$(python3 -c "import time; print(round(time.time() - $T0, 3))")

# B2. Packaged MCP replay (exact same inputs, edits, and undo through stdio JSON-RPC)
T1=$(python3 -c 'import time; print(time.time())')
python3 - "$PROJ" <<'PY' | "${RUN[@]}" "$APP" mcp > mcp_workflow.jsonl
import json, sys
p = sys.argv[1]
reqs = [
    {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "reference", "arguments": {"action": "compare", "recipe": f"{p}/fault.json", "lock": f"{p}/refs.lock.json", "out": f"{p}/mcp_before"}}},
    {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "apply", "arguments": {"recipe": f"{p}/fault.json", "ops": f"{p}/fix_ops.json", "out": f"{p}/mcp_fixed.json"}}},
    {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "reference", "arguments": {"action": "compare", "recipe": f"{p}/mcp_fixed.json", "lock": f"{p}/refs.lock.json", "out": f"{p}/mcp_after", "against": f"{p}/mcp_before/comparison.json"}}},
    {"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "apply", "arguments": {"recipe": f"{p}/mcp_fixed.json", "ops": f"{p}/undo_ops.json", "out": f"{p}/mcp_undone.json"}}},
    {"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "reference", "arguments": {"action": "compare", "recipe": f"{p}/mcp_undone.json", "lock": f"{p}/refs.lock.json", "out": f"{p}/mcp_undo_cmp", "against": f"{p}/mcp_after/comparison.json"}}},
]
for r in reqs:
    print(json.dumps(r))
PY
MCP_SEC=$(python3 -c "import time; print(round(time.time() - $T1, 3))")

python3 - "$CLI_SEC" "$MCP_SEC" "$PROJ" <<'PY'
import json, sys
from pathlib import Path
cli_s, mcp_s, proj = float(sys.argv[1]), float(sys.argv[2]), Path(sys.argv[3])
mcp_rows = [json.loads(line) for line in open("mcp_workflow.jsonl") if line.strip()]
assert len(mcp_rows) == 5 and all(not r["result"]["isError"] for r in mcp_rows), mcp_rows

def snout_finding(p):
    c = json.load(open(p))
    f = next((x for x in c["findings"] if x["code"] == "reference.region" and x["source"] == "side" and x["region"] == "snout"), None)
    iou = next(s["metrics"]["iou"] for s in c["sources"] if s["id"] == "side")
    return iou, f

c_iou0, c_f0 = snout_finding("cli_before/comparison.json")
m_iou0, m_f0 = snout_finding("mcp_before/comparison.json")
c_iou1, c_f1 = snout_finding("cli_after/comparison.json")
m_iou1, m_f1 = snout_finding("mcp_after/comparison.json")
c_iou2, c_f2 = snout_finding("cli_undo_cmp/comparison.json")
m_iou2, m_f2 = snout_finding("mcp_undo_cmp/comparison.json")

assert c_f0 is not None and m_f0 is not None
assert c_f0["owner"]["instances"] == m_f0["owner"]["instances"] == ["/parts/1"]
assert any(s["path"] == "/parts/1/params/radii/2" for s in c_f0["suggest"])
assert any(s["path"] == "/parts/1/params/radii/2" for s in m_f0["suggest"])
assert c_iou1 == m_iou1 == 1.0 and c_f1 is None and m_f1 is None
assert abs(c_iou2 - c_iou0) < 1e-6 and abs(m_iou2 - m_iou0) < 1e-6
assert Path("cli_undone.json").read_bytes() == Path("fault.json").read_bytes(), "CLI undo not byte-identical to baseline"
assert Path("mcp_undone.json").read_bytes() == Path("fault.json").read_bytes(), "MCP undo not byte-identical to baseline"
assert (proj / "cli_before/overlay_side.png").is_file() and (proj / "cli_after/overlay_side.png").is_file()
assert (proj / "mcp_before/overlay_side.png").is_file() and (proj / "mcp_after/overlay_side.png").is_file()

summary = {
    "fault": {"code": c_f0["code"], "region": c_f0["region"], "owner": c_f0["owner"]["instances"][0], "control": "/parts/1/params/radii/2"},
    "sideIou": {"before": c_iou0, "after": c_iou1, "undo": c_iou2},
    "cli": {"calls": 5, "elapsedSeconds": cli_s, "images": [str(proj / "cli_before/overlay_side.png"), str(proj / "cli_after/overlay_side.png")]},
    "mcp": {"calls": 5, "elapsedSeconds": mcp_s, "images": [str(proj / "mcp_before/overlay_side.png"), str(proj / "mcp_after/overlay_side.png")]},
    "parity": "exact",
}
print(json.dumps(summary, indent=2))
PY

echo "== C. Packaged Phase 4 swimmer reconstruction (v2 curved spine + branched fin + membrane) =="
"${RUN[@]}" "$APP" new --name Swimmer --template blank --out swimmer_v1.json > /dev/null
"${RUN[@]}" "$APP" migrate swimmer_v1.json --to 2 --out swimmer_v2.json > /dev/null
python3 - <<'PY'
import json
r = json.load(open("swimmer_v2.json"))
r["clay"]["voxel"] = 0.016
r["spine"].insert(1, {"id": "mid", "x": 0.35, "y": 0.63, "z": 0, "w": 0.16, "h": 0.18})
r["rig"]["spine"].insert(1, {"name": "bend", "station": "mid"})
hinge = {"type": "hinge", "axis": [0, 1, 0], "min": -30, "max": 30}
r["skeleton"] = {"joints": [
    {"id": "fin", "parent": "bend", "station": "mid", "at": [0.14, -0.04, 0], "rotate": [0, 0, -20], "mirror": True, "radius": 0.03},
    {"id": "fin_mid", "parent": "fin", "at": [0.12, 0, 0], "radius": 0.022},
    {"id": "fin_a", "parent": "fin_mid", "at": [0.1, 0, 0.05], "radius": 0.012, "constraint": hinge},
    {"id": "fin_b", "parent": "fin_mid", "at": [0.1, 0, -0.06], "radius": 0.012, "constraint": hinge},
    {"id": "fin_a_tip", "parent": "fin_a", "at": [0.08, 0, 0.03], "radius": 0.008},
    {"id": "fin_b_tip", "parent": "fin_b", "at": [0.08, 0, -0.04], "radius": 0.008},
]}
r["parts"] = [
    {"uid": "sail", "part": "prims", "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
     "params": {"chain": [[0, 0, 0], [0, 0.1, 0]], "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}},
    {"uid": "web", "part": "membrane", "mirror": True,
     "params": {"thickness": 0.006, "edge": 0.01, "columns": 10, "rows": 5, "rails": [
         [{"joint": "fin_mid", "at": [0.02, 0, 0.012]}, {"joint": "fin_a"}, {"joint": "fin_a_tip"}],
         [{"joint": "fin_mid", "at": [0.02, 0, -0.012]}, {"joint": "fin_b"}, {"joint": "fin_b_tip"}],
     ]}},
]
r["motion"] = {"locomotion": "axial_lateral", "include": ["swim"]}
r["expectations"] = {"clips": ["swim"]}
json.dump(r, open("swimmer_phase4.json", "w"), indent=2)
PY
"${RUN[@]}" "$APP" build swimmer_phase4.json --out swimmer_single --lods 6000 --clips swim > /dev/null
"${RUN[@]}" "$APP" build swimmer_phase4.json --out swimmer_multi --lods 6000,3000,1200 --clips swim > /dev/null
"${RUN[@]}" "$APP" motion audit swimmer_multi/swimmer.glb --clips swim > swimmer_audit.json
grep -q '"clean": true' swimmer_audit.json
"${RUN[@]}" "$APP" check swimmer_phase4.json --out swimmer_check > swimmer_check.json
grep -q '"pass": true' swimmer_check.json

echo "== D. Non-overwriting old-project recovery =="
ORIG_SHA=$(sha256sum swimmer_v2.json | awk '{print $1}')
if "${RUN[@]}" "$APP" migrate swimmer_v1.json --to 2 --out swimmer_v2.json 2>overwrite_err.json >/dev/null; then
  echo "FAIL: migrate overwrote existing swimmer_v2.json" >&2
  exit 1
fi
AFTER_SHA=$(sha256sum swimmer_v2.json | awk '{print $1}')
test "$ORIG_SHA" = "$AFTER_SHA"
mkdir -p recovered_project
cp "$ROOT/rust/crates/gb-tools/tests/fixtures/creatures/moth.recipe.json" recovered_project/moth_v1.json
"${RUN[@]}" "$APP" build recovered_project/moth_v1.json --out recovered_project/out --lods 12000 --clips wingbeat > /dev/null
test -s recovered_project/out/samara_moth.glb
echo "recovery non-overwrite sha256=$ORIG_SHA unchanged=true, recovered moth ok"

echo "== E. Headless Chrome browser viewer verification (empty, single-LOD, multi-LOD, missing WebGL 2) =="
"${RUN[@]}" "$APP" preview swimmer_single/swimmer.glb --out "single lod preview.html" > /dev/null
"${RUN[@]}" "$APP" preview swimmer_multi/swimmer.glb --out "multi lod preview.html" > /dev/null
node "$ROOT/rust/tools/test_viewer_browser.mjs" "$VIEWER" "$PROJ/single lod preview.html" "$PROJ/multi lod preview.html"

echo "PASS: packaged CLI/MCP agent workflow, Phase 4 reconstruction, recovery, and browser viewer checks all succeeded."
