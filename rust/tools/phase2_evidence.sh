#!/usr/bin/env bash
# Phase 2 evidence for docs/construction-roadmap.md, run through the real
# CLI binary. Usage: rust/tools/phase2_evidence.sh GLOBBERATOR_BINARY WORK_DIR
# Prints each check and its result; exits non-zero on the first failure.
# GLB matrices and PNG pixels are decoded with the Python standard library.
set -euo pipefail
G=$(realpath "$1"); W=$2
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
FIX=$ROOT/rust/crates/gb-tools/tests/fixtures/legacy
if [ -e "$W" ] && [ -n "$(ls -A "$W")" ]; then echo "choose a new or empty WORK_DIR: $W" >&2; exit 2; fi
mkdir -p "$W"; cd "$W"
echo "checkout: $(git -C "$ROOT" rev-parse --short HEAD)"

build() { "$G" build "$1" --out "$2" --voxel 0.016 --lods 3000 > "$2.json"
  python3 -I -c 'import json,sys; r=json.load(open(sys.argv[1])); v=r["validation"]; assert v["errors"]==0, v; print(r["glb"])' "$2.json"; }
field() { python3 -I -c 'import json,sys; d=json.load(sys.stdin); print(json.dumps(eval(sys.argv[1], {"d": d})))' "$1"; }
sha() { sha256sum "$1" | cut -c1-16; }
fails() { # command must fail without writing $1; prints the diagnostic
  local out=$1; shift
  if "$G" "$@" 2>err.json >/dev/null; then echo "UNEXPECTED SUCCESS: $*"; exit 1; fi
  printf 'wrote %s: %s, ' "$out" "$([ -e "$out" ] && echo yes || echo no)"
  field '{k: d["diagnostic"][k] for k in ("code","path","id")}' < err.json; }

cat > lib.py <<'PY'
import json, struct, zlib
def glb(path):
    b = open(path, "rb").read(); n = struct.unpack("<I", b[12:16])[0]
    j = json.loads(b[20:20 + n]); o = 20 + n; m = struct.unpack("<I", b[o:o + 4])[0]
    return j, b[o + 8:o + 8 + m]
def clips(path):
    j, _ = glb(path); return [a["name"] for a in j.get("animations", [])]
def binds(path):
    """World bind position per joint: inverse of each inverse bind matrix."""
    j, bin_ = glb(path); s = j["skins"][0]; a = j["accessors"][s["inverseBindMatrices"]]
    v = j["bufferViews"][a["bufferView"]]; at = v.get("byteOffset", 0) + a.get("byteOffset", 0); out = {}
    for i, node in enumerate(s["joints"]):
        f = struct.unpack("<16f", bin_[at + 64 * i: at + 64 * i + 64]); m = lambda r, c: f[c * 4 + r]
        A = [[m(r, c) for c in range(3)] for r in range(3)]; t = [m(r, 3) for r in range(3)]
        det = (A[0][0] * (A[1][1] * A[2][2] - A[1][2] * A[2][1]) - A[0][1] * (A[1][0] * A[2][2] - A[1][2] * A[2][0])
               + A[0][2] * (A[1][0] * A[2][1] - A[1][1] * A[2][0]))
        cof = lambda r, c: (A[(c + 1) % 3][(r + 1) % 3] * A[(c + 2) % 3][(r + 2) % 3] - A[(c + 1) % 3][(r + 2) % 3] * A[(c + 2) % 3][(r + 1) % 3]) / det
        inv = [[cof(r, c) for c in range(3)] for r in range(3)]
        out[j["nodes"][node]["name"]] = [-sum(inv[r][k] * t[k] for k in range(3)) for r in range(3)]
    return out
def png(path):
    """Decoded RGB rows of an 8-bit RGB or RGBA PNG."""
    b = open(path, "rb").read(); i = 8; data = b""; w = h = ct = 0
    while i < len(b):
        n = struct.unpack(">I", b[i:i + 4])[0]; k = b[i + 4:i + 8]; c = b[i + 8:i + 8 + n]
        if k == b"IHDR": w, h, _, ct = struct.unpack(">IIBB", c[:10])
        if k == b"IDAT": data += c
        i += 12 + n
    bpp = 4 if ct == 6 else 3; raw = zlib.decompress(data); stride = w * bpp; rows = []; prev = bytearray(stride)
    for y in range(h):
        ft = raw[y * (stride + 1)]; line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0; up = prev[x]; c = prev[x - bpp] if x >= bpp else 0
            if ft == 1: line[x] = (line[x] + a) & 255
            elif ft == 2: line[x] = (line[x] + up) & 255
            elif ft == 3: line[x] = (line[x] + (a + up) // 2) & 255
            elif ft == 4:
                p = a + up - c; pa, pb, pc = abs(p - a), abs(p - up), abs(p - c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else up if pb <= pc else c)) & 255
        rows.append([tuple(line[x * bpp:x * bpp + 3]) for x in range(w)]); prev = line
    return w, h, rows
def mask(path):
    w, h, rows = png(path)
    return w, h, [[0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2] < 170 for p in r] for r in rows]
def sag(w, h, m):
    cols = [x for x in range(w) if any(m[y][x] for y in range(h))]; a, b = cols[0], cols[-1]
    row = lambda x: (lambda r: sum(r) / len(r))([y for y in range(h) if m[y][x]])
    at = lambda f: row(a + round((b - a) * f))
    return at(0.5) - 0.5 * (at(0.12) + at(0.88))
sub = lambda a, b: [x - y for x, y in zip(a, b)]
add = lambda a, b: [x + y for x, y in zip(a, b)]
scale = lambda a, s: [x * s for x in a]
dot = lambda a, b: sum(x * y for x, y in zip(a, b))
norm = lambda a: dot(a, a) ** 0.5
r6 = lambda v: [round(x, 6) for x in v]
PY
py() { PYTHONPATH="$W" python3 -c "from lib import *; $1"; }

# The integration slice swimmer: the blank, station mid with bone bend, the
# describe --examples sail on mid, and an authored swim.
"$G" new --template blank --name Swimmer --out blank.json >/dev/null
python3 -I - <<'PY'
import json, copy
b = json.load(open("blank.json"))
def swimmer(version, x=None):
    r = copy.deepcopy(b); r["version"] = version; r["clay"]["voxel"] = 0.016
    mid = {"id": "mid", "y": 0.63, "z": 0, "w": 0.16, "h": 0.18}
    if x is not None: mid["x"] = x
    r["spine"].insert(1, mid); r["rig"]["spine"].insert(1, {"name": "bend", "station": "mid"})
    r["parts"] = [{"uid": "sail", "part": "prims", "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
        "params": {"chain": [[0, 0, 0], [0, 0.12, 0], [0, 0.22, 0]], "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}}]
    r["motion"] = {"locomotion": "axial_lateral", "include": ["swim"]}
    return r
json.dump(swimmer(1), open("v1_control.json", "w"), indent=1)
r = swimmer(1)
r["spine"][1].update({"x": 0.35, "roll": 30, "left": 0.3, "ventral": 0.05, "exponent": 4})
json.dump(r, open("v1_ignored.json", "w"), indent=1)
json.dump(swimmer(1, 0.35), open("v1_offset.json", "w"), indent=1)
json.dump(swimmer(2), open("v2_control.json", "w"), indent=1)
json.dump(swimmer(2, 0.35), open("v2_offset.json", "w"), indent=1)
PY

echo "## Version 1 control: x, roll and extents stay ignored"
"$G" rig resolve v1_ignored.json | field '[(w["code"], w["path"]) for w in d["warnings"]]'
"$G" render v1_control.json --views top --size 240x180 --out top_v1_control >/dev/null
"$G" render v1_ignored.json --views top --size 240x180 --out top_v1_ignored >/dev/null
py "assert png('top_v1_control/top.png') == png('top_v1_ignored/top.png'); print('decoded top view: identical pixels')"
A=$(build v1_control.json glb_v1_control); B=$(build v1_ignored.json glb_v1_ignored)
cmp "$A" "$B" && echo "GLB with ignored fields == control GLB (byte-identical, sha $(sha "$A"))"
echo "legacy fixtures: see cargo test --test legacy_controls (clip lists and bind transforms pinned at 38a27c6)"

echo "## Explicit migration"
"$G" migrate v1_offset.json --to 2 --out migrated.json | field '{k: d[k] for k in ("from","to","applied","pinned","moved")}'
"$G" migrate migrated.json --to 2 --out migrated_again.json | field '{k: d[k] for k in ("unchanged","applied","moved")}'
cmp migrated.json migrated_again.json && echo "migrating twice: byte-identical"
"$G" migrate v1_control.json --to 2 --out planar.json | field '{k: d[k] for k in ("applied","pinned","moved")}'
fails zero_v2.json migrate "$FIX/zero_radius.recipe.json" --to 2 --out zero_v2.json
before=$(sha migrated.json)
if "$G" migrate v1_offset.json --to 2 --out migrated.json 2>err.json >/dev/null; then echo "UNEXPECTED SUCCESS: overwrote migrated.json"; exit 1; fi
echo "existing destination refused, migrated.json $before -> $(sha migrated.json): $(field 'd["error"][:90]' < err.json)"
for f in "$FIX/quadruped.recipe.json" "$ROOT"/rust/examples/*/recipe.json; do
  n=$(basename "$(dirname "$f")"); [ "$n" = legacy ] && n=quadruped
  "$G" migrate "$f" --to 2 --out "mig_$n.json" | field '{"recipe": "'"$n"'", "pinned": [(p["uid"], p["degrees"]) for p in d["pinned"]], "moved": len(d["moved"]), "largest": max([m.get("distance", 0) for m in d["moved"]] or [0])}'
done

echo "## Curved swimmer probe (version 2, mid moved +0.35 X)"
"$G" rig resolve v2_control.json > rc.json; "$G" rig resolve v2_offset.json > ro.json
"$G" describe v2_control.json > dc.json; "$G" describe v2_offset.json > do.json
C=$(build v2_control.json glb_v2_control); O=$(build v2_offset.json glb_v2_offset)
for f in glb_v2_control glb_v2_offset; do field '{"glb": d["glb"].split("/")[-2], "validation": d["validation"], "clips": list(d["clips"])}' < $f.json; done
py "
import json
rest = lambda f: {b['bone']: b['rest'] for b in json.load(open(f))['bones']}
rc, ro = rest('rc.json'), rest('ro.json'); bc, bo = binds('$C'), binds('$O')
gc, go = sub(rc['pelvis'], [0, 0.5, -0.5]), sub(ro['pelvis'], [0, 0.5, -0.5])
print('grounding shift (resolver): control', r6(gc), 'offset', r6(go))
d = sub(ro['bend'], rc['bend']); print('resolver bend delta', r6(d), 'minus grounding', r6(sub(d, sub(go, gc))))
g = sub(bo['pelvis'], bc['pelvis']); d = sub(bo['bend'], bc['bend'])
print('GLB bind bend delta', r6(d), 'grounding', r6(g), 'minus grounding', r6(sub(d, g)))
print('GLB vs resolver, largest difference:', max(norm(sub(bc[k], rc[k])) for k in rc if k in bc), max(norm(sub(bo[k], ro[k])) for k in ro if k in bo))
for name, D, R, G in (('control', 'dc.json', rc, gc), ('offset', 'do.json', ro, go)):
    f = json.load(open(D))['frames']; st = f['stations'][1]; m = f['mounts'][0]
    c, t, l, u = st['center'], st['tangent'], st['lateral'], st['up']
    mount = add(c, scale(u, 0.18 * 0.15))
    print(name, 'mid frame: center', c, 'tangent', t, 'lateral', l, 'up', u)
    print(name, 'sail mount point', m['point'], 'expected', r6(mount), 'frame', m['frame'])
    for bone, local in (('sail_1', [0, 0.12, 0]), ('sail_end', [0, 0.22, 0])):
        want = add(add(mount, add(add(scale(l, local[0]), scale(u, local[1])), scale(t, local[2]))), G)
        print(name, bone, 'resolver', r6(R[bone]), 'transported frame', r6(want), 'error %.2e' % norm(sub(R[bone], want)))
"
"$G" render v2_control.json --views top --size 240x180 --out top_v2_control >/dev/null
"$G" render v2_offset.json --views top --size 240x180 --out top_v2_offset >/dev/null
py "
w, h, a = mask('top_v2_control/top.png'); _, _, b = mask('top_v2_offset/top.png')
print('top view: %d trunk pixels changed; sag toward +X: control %.1f px, offset %.1f px' % (sum(x != y for ra, rb in zip(a, b) for x, y in zip(ra, rb)), sag(w, h, a), sag(w, h, b)))
print('reimported clips: control', clips('$C'), 'offset', clips('$O'))
"

echo "## Paired library part on the bent trunk"
python3 -I - <<'PY'
import json
for n in ("v2_control", "v2_offset"):
    r = json.load(open(n + ".json"))
    r["parts"].append({"uid": "ear", "part": "ear_pinna", "mount": {"bind": ["r0", "mid", 1], "theta": 40, "depth": 1}})
    json.dump(r, open(n + "_ears.json", "w"), indent=1)
PY
"$G" rig resolve v2_offset_ears.json > ears.json; "$G" describe v2_offset_ears.json > ears_d.json
py "
import json
inst = {i['id']['side']: i for i in json.load(open('ears.json'))['anatomy']['instances'] if i['id']['uid'] == 'ear'}
st = json.load(open('ears_d.json'))['frames']['stations'][1]; c, l = st['center'], st['lateral']
L, R = inst['left']['attachment']['point'], inst['right']['attachment']['point']
local = sub(L, scale(l, 2 * dot(sub(L, c), l)))
print('ear_R seat', r6(R), 'local mirror of ear_L', r6(local), 'error %.2e' % norm(sub(R, local)), '; world-X mirror is %.3f away' % norm(sub(R, [-L[0], L[1], L[2]])))
print('parents', inst['left']['transformParent'], inst['right']['transformParent'])
"

echo "## Exit shapes (version 2)"
python3 -I - <<'PY'
import json
st = lambda i, x, y, z: {"id": i, "x": x, "y": y, "z": z, "w": 0.12, "h": 0.12}
shapes = {
  "straight": [st("a", 0, 0.5, -0.5), st("b", 0, 0.5, 0), st("c", 0, 0.5, 0.5)],
  "vertical": [st("a", 0, 0.2, 0), st("b", 0, 0.6, 0), st("c", 0, 1.0, 0)],
  "s_bend": [st("a", 0, 0.5, -0.6), st("b", 0.2, 0.5, -0.2), st("c", -0.2, 0.5, 0.2), st("d", 0, 0.5, 0.6)],
  "rolled": [{"id": "a", "y": 0.5, "z": -0.5, "w": 0.1, "h": 0.1}, {"id": "b", "x": 0.1, "y": 0.55, "z": 0, "left": 0.22, "right": 0.08,
             "dorsal": 0.16, "ventral": 0.06, "exponent": 3, "roll": 35}, {"id": "c", "y": 0.5, "z": 0.5, "w": 0.1, "h": 0.1, "roll": 70}],
  "tight": [st("a", 0, 0.5, -0.5), st("b", 0, 0.5, 0), st("c", 0.3, 0.5, 0.25), st("d", 0.55, 0.5, 0)],
  "fold": [{"id": "a", "y": 0.5, "z": -0.4, "w": 0.25, "h": 0.25}, {"id": "b", "y": 0.5, "z": 0, "w": 0.25, "h": 0.25},
           {"id": "c", "x": 0.18, "y": 0.5, "z": 0.12, "w": 0.25, "h": 0.25}, {"id": "d", "x": 0.3, "y": 0.5, "z": -0.05, "w": 0.25, "h": 0.25}],
  "reversal": [st("a", 0, 0.5, -0.5), st("b", 0, 0.5, 0), st("c", 0, 0.52, -0.4)],
}
for n, s in shapes.items():
    json.dump({"format": "globberator3js.recipe", "version": 2, "name": n, "clay": {"voxel": 0.016}, "spine": s,
               "rig": {"spine": [{"name": "pelvis", "station": s[0]["id"]}, {"name": "chest", "station": s[-1]["id"]}]},
               "body": {"part": "spine_body", "params": {}}, "limbs": [], "parts": [], "motion": {"include": []}}, open(n + ".json", "w"))
PY
for n in straight vertical s_bend rolled tight; do
  build $n.json shape_$n >/dev/null
  field '{"shape": "'"$n"'", "validation": d["validation"], "clips": list(d["clips"]), "warnings": [w["code"] for w in d.get("warnings", [])]}' < shape_$n.json
done
fails shape_fold/creature.glb build fold.json --out shape_fold
fails shape_reversal/creature.glb build reversal.json --out shape_reversal
echo "rig inspect spine sheet: $("$G" rig inspect v2_offset.json --out inspect --top 1 | field 'd["spineSheet"].split("/")[-1]')"

echo "## Base radius under side extents (version 2)"
python3 -I - <<'PY'
import json
for n, k, v, sides in (("zero_w", "w", 0, {"left": 0.16, "right": 0.2}), ("negative_h", "h", -0.1, {"dorsal": 0.2, "ventral": 0.15})):
    r = json.load(open("v2_control.json")); r["spine"][1].update({k: v, **sides})
    json.dump(r, open(n + ".json", "w"), indent=1)
PY
fails radius_w/swimmer.glb build zero_w.json --out radius_w
fails radius_h/swimmer.glb build negative_h.json --out radius_h

echo "## surface inverts the section model mounts use"
python3 -I - <<'PY'
import json
st = lambda i, z, e: {"id": i, "y": 0.5, "z": z, "w": 0.2, "h": 0.2, "exponent": e}
for e in (4, 2):
    json.dump({"format": "globberator3js.recipe", "version": 2, "name": "sq%d" % e, "spine": [st("a", -0.5, e), st("b", 0, e), st("c", 0.5, e)],
               "rig": {"spine": [{"name": "pelvis", "station": "a"}, {"name": "chest", "station": "c"}]},
               "body": {"part": "spine_body", "params": {}}, "limbs": [], "parts": [], "motion": {"include": []}}, open("sq%d.json" % e, "w"))
PY
for e in 4 2; do
  # The mount at theta 45, depth 1 on station b, then query its point.
  P=$(python3 -I -c 'import math,sys; e=float(sys.argv[1]); c=math.cos(math.pi/4)**(2/e); print(0.2*c, 0.5+0.2*c, 0)' $e)
  "$G" surface sq$e.json $P | field '{"exponent": '"$e"', "point": d["point"], "theta": d["mount"]["theta"], "depth": d["mount"]["depth"], "side": d["side"]}'
done
echo "end-to-end remount on a bent, rolled, asymmetric superellipse with an ellipse control: cargo test --test spine_v2 surface_answers_remount_on_superellipse_and_ellipse_sections"
