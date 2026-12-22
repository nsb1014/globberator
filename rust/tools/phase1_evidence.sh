#!/usr/bin/env bash
# Phase 1 evidence for docs/construction-roadmap.md, run through the real
# CLI binary. Usage: rust/tools/phase1_evidence.sh GLOBBERATOR_BINARY WORK_DIR
# Prints each check and its result; exits non-zero on the first failure.
set -euo pipefail
G=$(realpath "$1"); W=$2
FIX=$(cd "$(dirname "$0")/../crates/gb-tools/tests/fixtures/legacy" && pwd)
if [ -e "$W" ] && [ -n "$(ls -A "$W")" ]; then echo "choose a new or empty WORK_DIR: $W" >&2; exit 2; fi
mkdir -p "$W"; cd "$W"

clips() { # exported animation names, read from the GLB container itself
  python3 -I -c 'import json,struct,sys
b=open(sys.argv[1],"rb").read(); n=struct.unpack("<I",b[12:16])[0]; g=json.loads(b[20:20+n])
print(json.dumps([a["name"] for a in g.get("animations",[])]), "skins=%d" % len(g.get("skins",[])))' "$1"
}
build() { "$G" build "$1" --out "$2" --voxel 0.016 --lods 3000 | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["glb"])'; }
field() { python3 -I -c 'import json,sys; d=json.load(sys.stdin); print(json.dumps(eval(sys.argv[1], {"d": d})))' "$1"; }
sha() { sha256sum "$1" | cut -c1-16; }
echo "checkout: $(git -C "$FIX" rev-parse --short HEAD)"

echo "## Default parity"
"$G" new --out default.json | field '{k: d.get(k) for k in ("template","defaulted","note")}'
"$G" new --template blank --out explicit.json | field '{k: d.get(k) for k in ("template","defaulted")}'
cmp default.json explicit.json && echo "default.json == explicit.json (byte-identical)"
field 'd["motion"]' < default.json

echo "## Exported clip lists"
echo "default blank: $(clips "$(build default.json blank)")"
python3 -I - <<'PY'
import json
r = json.load(open("default.json"))
r["spine"].insert(1, {"id": "mid", "y": 0.63, "z": 0, "w": 0.16, "h": 0.18})
r["rig"]["spine"].insert(1, {"name": "bend", "station": "mid"})
r["motion"] = {"locomotion": "axial_lateral", "include": ["swim"]}
json.dump(r, open("swim.json", "w"))
r["spine"][1]["x"] = 0.35
json.dump(r, open("swim_x.json", "w"))
PY
echo "blank + authored swim: $(clips "$(build swim.json swim)")"

echo "## Legacy parity"
if "$G" new --template quadruped --out quadruped.json 2>quad_err.json >/dev/null; then
  echo "UNEXPECTED: removed quadruped starter succeeded" >&2; exit 1
fi
grep -q 'new --template blank' quad_err.json && echo "removed quadruped starter rejected cleanly"
for n in quadruped old_blank native_core six_leg zero_radius; do
  echo "$n: $(clips "$(build "$FIX/$n.recipe.json" "legacy_$n")")"
done
"$G" motion plan "$FIX/six_leg.recipe.json" | field '[(c["name"], c["reason"]) for c in d["clips"]]'

echo "## Core swap"
REV=$("$G" rig resolve default.json | field 'd["revision"]' | tr -d '"')
echo '[{"op":"swapCore","body":{"part":"urchin_test"},"mounts":{}}]' > swap.json
"$G" rig resolve default.json --ops swap.json --revision "$REV" --out core.json | field '{k: d[k] for k in ("applicable","addedBones","removedBones")}'
"$G" rig resolve core.json | field '[b["bone"] for b in d["bones"]]'

echo "## Atomic failures (source digest before -> after, output written?)"
attempt() { local before; before=$(sha default.json)
  if "$G" "$@" 2>err.json >/dev/null; then echo "UNEXPECTED SUCCESS: $*"; exit 1; fi
  printf '%s -> %s, next.json exists: %s, ' "$before" "$(sha default.json)" "$([ -e next.json ] && echo yes || echo no)"
  field '{k: d["diagnostic"][k] for k in ("code","path")}' < err.json; }
attempt rig resolve default.json --ops swap.json --revision 0000stale --out next.json
echo '[{"op":"set","path":"spine.0.w","value":-1}]' > neg.json
attempt apply default.json neg.json --out next.json
echo '{"uid":"fin","part":"prims","params":{"chain":[[0,0,0],[0,0.1,0]],"shapes":[{"type":"cone","a":[0,0,0],"b":[0,0.1,0],"r":[0.03,0.01]}]}}' > fin.json
attempt attach default.json fin.json --on MISSING --out next.json
cp "$FIX/zero_radius.recipe.json" zero.json
echo '[{"op":"set","path":"spine.2.h","value":0}]' > zero_edit.json
before=$(sha zero.json)
if "$G" apply zero.json zero_edit.json --out next.json 2>err.json >/dev/null; then echo "UNEXPECTED SUCCESS: new zero radius"; exit 1; fi
printf 'zero-radius recipe %s -> %s, next.json exists: %s, ' "$before" "$(sha zero.json)" "$([ -e next.json ] && echo yes || echo no)"
field '{k: d["diagnostic"][k] for k in ("code","path")}' < err.json
echo "zero-radius recipe loads: $("$G" rig resolve zero.json | field '[b["bone"] for b in d["bones"]]')"

echo "## Ignored station x (version 1)"
"$G" rig resolve swim_x.json | field 'd["warnings"]'
cmp "$(build swim.json glb_c)" "$(build swim_x.json glb_x)" && echo "GLB with ignored x == control GLB (byte-identical)"
