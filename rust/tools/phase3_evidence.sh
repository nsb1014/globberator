#!/usr/bin/env bash
# Phase 3 evidence for docs/construction-roadmap.md, run through the real
# CLI binary. Usage: rust/tools/phase3_evidence.sh GLOBBERATOR_BINARY WORK_DIR
# Prints each check and its result; exits non-zero on the first failure.
# GLB matrices and clips are decoded with the Python standard library.
set -euo pipefail
G=$(realpath "$1"); W=$2
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
if [ -e "$W" ] && [ -n "$(ls -A "$W")" ]; then echo "choose a new or empty WORK_DIR: $W" >&2; exit 2; fi
mkdir -p "$W"; cd "$W"
echo "checkout: $(git -C "$ROOT" rev-parse --short HEAD)"

build() { "$G" build "$1" --out "$2" --voxel 0.016 --lods 3000 > "$2.json"
  python3 -I -c 'import json,sys; r=json.load(open(sys.argv[1])); v=r["validation"]; assert v["errors"]==0, v; print(r["glb"])' "$2.json"; }
field() { python3 -I -c 'import json,sys; d=json.load(sys.stdin); print(json.dumps(eval(sys.argv[1], {"d": d})))' "$1"; }
fails() { # command must fail without writing $1; prints the diagnostic
  local out=$1; shift
  if "$G" "$@" 2>err.json >/dev/null; then echo "UNEXPECTED SUCCESS: $*"; exit 1; fi
  printf 'wrote %s: %s, ' "$out" "$([ -e "$out" ] && echo yes || echo no)"
  field '{k: d["diagnostic"][k] for k in ("code","path","id")}' < err.json; }

cat > lib.py <<'PY'
import json, struct, math
def glb(path):
    b = open(path, "rb").read(); n = struct.unpack("<I", b[12:16])[0]
    j = json.loads(b[20:20 + n]); o = 20 + n; m = struct.unpack("<I", b[o:o + 4])[0]
    return j, b[o + 8:o + 8 + m]
def accessor(j, bin_, k):
    a = j["accessors"][k]; v = j["bufferViews"][a["bufferView"]]; at = v.get("byteOffset", 0) + a.get("byteOffset", 0)
    w = {"SCALAR": 1, "VEC3": 3, "VEC4": 4, "MAT4": 16}[a["type"]]
    return [struct.unpack("<%df" % w, bin_[at + 4 * w * i: at + 4 * w * (i + 1)]) for i in range(a["count"])]
def clips(path):
    j, _ = glb(path); return [a["name"] for a in j.get("animations", [])]
def parents(path):
    j, _ = glb(path); names = [n.get("name") for n in j["nodes"]]; out = {}
    for i, n in enumerate(j["nodes"]):
        for c in n.get("children", []): out[names[c]] = names[i]
    return out
def binds(path):
    """World bind position per joint: inverse of each translation-only inverse bind matrix."""
    j, bin_ = glb(path); s = j["skins"][0]; out = {}
    for node, f in zip(s["joints"], accessor(j, bin_, s["inverseBindMatrices"])):
        assert max(abs(f[c * 4 + r] - (r == c)) for r in range(3) for c in range(3)) < 1e-6, "bind has a rotation"
        out[j["nodes"][node]["name"]] = [-f[12], -f[13], -f[14]]
    return out
def qmat(q):
    x, y, z, w = q
    return [[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
            [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
            [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]]
def key_times(path, clip):
    j, bin_ = glb(path); a = next(a for a in j["animations"] if a["name"] == clip)
    return sorted({round(t[0], 6) for s in a["samplers"] for t in accessor(j, bin_, s["input"])})
def world(path, clip=None, t=0.0):
    """World position and axes (columns) of every node, at a key time of a clip."""
    j, bin_ = glb(path); nodes = j["nodes"]
    trs = [[list(n.get("translation", [0, 0, 0])), list(n.get("rotation", [0, 0, 0, 1])), list(n.get("scale", [1, 1, 1]))] for n in nodes]
    if clip:
        a = next(a for a in j["animations"] if a["name"] == clip)
        for ch in a["channels"]:
            s = a["samplers"][ch["sampler"]]; ts = [x[0] for x in accessor(j, bin_, s["input"])]; vs = accessor(j, bin_, s["output"])
            k = min(range(len(ts)), key=lambda i: abs(ts[i] - t)); assert abs(ts[k] - t) < 1e-5, "sample only at key times"
            trs[ch["target"]["node"]][{"translation": 0, "rotation": 1, "scale": 2}[ch["target"]["path"]]] = list(vs[k])
    parent = {c: i for i, n in enumerate(nodes) for c in n.get("children", [])}
    memo = {}
    def at(i):
        if i in memo: return memo[i]
        t_, q, s = trs[i]; R = qmat(q); R = [[R[r][c] * s[c] for c in range(3)] for r in range(3)]
        if i in parent:
            p, P = at(parent[i]); pos = [p[r] + sum(P[r][c] * t_[c] for c in range(3)) for r in range(3)]
            R = [[sum(P[r][k] * R[k][c] for k in range(3)) for c in range(3)] for r in range(3)]
        else: pos = t_
        memo[i] = (pos, R); return memo[i]
    return {n.get("name"): at(i) for i, n in enumerate(nodes)}
sub = lambda a, b: [x - y for x, y in zip(a, b)]
add = lambda a, b: [x + y for x, y in zip(a, b)]
scale = lambda a, s: [x * s for x in a]
dot = lambda a, b: sum(x * y for x, y in zip(a, b))
norm = lambda a: dot(a, a) ** 0.5
col = lambda R, k: [R[0][k], R[1][k], R[2][k]]
local = lambda R, v: [dot(col(R, k), v) for k in range(3)]
reflect = lambda p, o, n: sub(p, scale(n, 2 * dot(sub(p, o), n)))
r6 = lambda v: [round(x, 6) for x in v]
rest = lambda f: {b["bone"]: b["rest"] for b in json.load(open(f))["bones"]}
PY
py() { PYTHONPATH="$W" python3 -c "from lib import *; $1"; }

# The integration slice swimmer of phase 2, in version 2, with a mirrored fin
# branched from bend, bound to mid and splitting into two tips.
"$G" new --template blank --name Swimmer --out blank.json >/dev/null
python3 -I - <<'PY'
import json, copy
b = json.load(open("blank.json"))
FINS = [
    {"id": "fin_b", "parent": "fin_mid", "at": [0.1, 0, -0.06], "radius": 0.012},
    {"id": "fin_a", "parent": "fin_mid", "at": [0.1, 0, 0.05], "radius": 0.012},
    {"id": "fin_mid", "parent": "fin", "at": [0.12, 0, 0], "radius": 0.022},
    {"id": "fin", "parent": "bend", "station": "mid", "at": [0.14, -0.04, 0], "rotate": [0, 0, -20], "mirror": True, "radius": 0.03}]
def swimmer(x=None, fins=True):
    r = copy.deepcopy(b); r["version"] = 2; r["clay"]["voxel"] = 0.016
    mid = {"id": "mid", "y": 0.63, "z": 0, "w": 0.16, "h": 0.18}
    if x is not None: mid["x"] = x
    r["spine"].insert(1, mid); r["rig"]["spine"].insert(1, {"name": "bend", "station": "mid"})
    r["parts"] = [{"uid": "sail", "part": "prims", "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
        "params": {"chain": [[0, 0, 0], [0, 0.12, 0], [0, 0.22, 0]], "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}}]
    r["motion"] = {"locomotion": "axial_lateral", "include": ["swim"]}
    if fins: r["skeleton"] = {"joints": copy.deepcopy(FINS)}
    return r
json.dump(swimmer(), open("control.json", "w"), indent=1)
json.dump(swimmer(0.35), open("offset.json", "w"), indent=1)
json.dump(swimmer(0.35, fins=False), open("plain.json", "w"), indent=1)
arm = swimmer(0.35)
arm["skeleton"]["joints"] += [
    {"id": "arm", "parent": "bend", "station": "mid", "at": [0.12, 0.06, 0.12], "rotate": [10, 20, -15], "mirror": True, "radius": 0.02},
    {"id": "arm_tip", "parent": "arm", "at": [0.1, 0, 0], "radius": 0.014, "constraint": {"type": "hinge", "axis": [0, 0.3, 1], "min": -15, "max": 40}},
    {"id": "arm_end", "parent": "arm_tip", "at": [0.08, 0.01, 0.02], "radius": 0.008}]
json.dump(arm, open("arm.json", "w"), indent=1)
tail = swimmer(0.35)
tail["skeleton"]["joints"] += [
    {"id": "tail0", "parent": "pelvis", "at": [0, 0.05, -0.12], "radius": 0.03, "constraint": {"type": "swing", "axis": [0, 0, -1], "cone": 25, "twist": [-10, 10]}},
    {"id": "tail1", "parent": "tail0", "at": [0, 0, -0.1], "radius": 0.024, "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": -30, "max": 30}},
    {"id": "tail2", "parent": "tail1", "at": [0, 0, -0.1], "radius": 0.018, "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": -30, "max": 30}},
    {"id": "tail3", "parent": "tail2", "at": [0, 0, -0.08], "radius": 0.012}]
json.dump(tail, open("tail.json", "w"), indent=1)
PY

echo "## Integration slice: branched two-tip fin, station mid moved +0.35 X"
"$G" rig resolve control.json > rc.json; "$G" rig resolve offset.json > ro.json; "$G" rig resolve plain.json > rp.json
"$G" describe control.json > dc.json; "$G" describe offset.json > do.json
C=$(build control.json glb_control); O=$(build offset.json glb_offset); P=$(build plain.json glb_plain)
for f in glb_control glb_offset glb_plain; do field '{"glb": d["glb"].split("/")[-2], "validation": d["validation"], "clips": list(d["clips"])}' < $f.json; done
py "
import json
TIPS = ['fin_L', 'fin_mid_L', 'fin_a_L', 'fin_b_L']
rc, ro = rest('rc.json'), rest('ro.json')
frames = {}
for name, D, R in (('control', 'dc.json', rc), ('offset', 'do.json', ro)):
    st = json.load(open(D))['frames']['stations'][1]; g = sub(R['pelvis'], [0, 0.5, -0.5])
    c, A = add(st['center'], g), [st['lateral'], st['up'], st['tangent']]
    R3 = [[A[k][r] for k in range(3)] for r in range(3)]; frames[name] = (c, R3)
    print(name, 'mid centre', r6(c), 'lateral', r6(A[0]), 'grounding', r6(g))
    worst, far = 0, 9
    for t in TIPS:
        l, r = R[t], R[t.replace('_L', '_R')]
        worst = max(worst, norm(sub(r, reflect(l, c, A[0]))))
        far = min(far, norm(sub(r, [2 * c[0] - l[0], l[1], l[2]])))
    print('  pairs vs local mirror across lateral: max %.2e; nearest world-X mirror %.3f away' % (worst, far))
for t in ['fin_a_L', 'fin_b_L', 'fin_a_R', 'fin_b_R']:
    lc, lo = local(frames['control'][1], sub(rc[t], frames['control'][0])), local(frames['offset'][1], sub(ro[t], frames['offset'][0]))
    print('%-8s world delta %s; in the mid frame control %s offset %s (diff %.1e)' % (t, r6(sub(ro[t], rc[t])), r6(lc), r6(lo), norm(sub(lc, lo))))
print('bend world delta', r6(sub(ro['bend'], rc['bend'])))
for glb, R, name in (('$C', rc, 'control'), ('$O', ro, 'offset')):
    b, p = binds(glb), parents(glb)
    print(name, 'GLB binds vs resolver, max %.2e over %d bones' % (max(norm(sub(b[k], R[k])) for k in R), len(R)),
          '; parents', {k: p[k] for k in ['fin_L', 'fin_R', 'fin_mid_L', 'fin_mid_R', 'fin_a_L', 'fin_b_L', 'fin_a_R', 'fin_b_R']}, '; clips', clips(glb))
"

echo "## Playback of both tips through swim (reimported GLB, every key)"
py "
for glb, R, name in (('$C', rest('rc.json'), 'control'), ('$O', rest('ro.json'), 'offset')):
    times = key_times(glb, 'swim'); start = world(glb, 'swim', times[0])
    ride = pair = 0; travel = {}; turned = 0
    lat0 = local([[1,0,0],[0,1,0],[0,0,1]], [1, 0, 0])
    for t in times:
        w = world(glb, 'swim', t); b, Rb = w['bend']; turned = max(turned, norm(sub(col(Rb, 0), [1, 0, 0])))
        for tip in ['fin_L', 'fin_mid_L', 'fin_a_L', 'fin_b_L', 'fin_R', 'fin_mid_R', 'fin_a_R', 'fin_b_R']:
            ride = max(ride, norm(sub(local(Rb, sub(w[tip][0], b)), sub(R[tip], R['bend']))))
            travel[tip] = max(travel.get(tip, 0), norm(sub(w[tip][0], start[tip][0])))
        # The pair stays opposite across bend's animated copy of the rest lateral axis.
        rest_lat = [ (R['fin_L'][k] - R['fin_R'][k]) for k in range(3) ]; rest_lat = scale(rest_lat, 1 / norm(rest_lat))
        lat = [sum(Rb[r][k] * rest_lat[k] for k in range(3)) for r in range(3)]
        for tip in ['fin_a', 'fin_b']:
            pair = max(pair, norm(sub(w[tip + '_R'][0], reflect(w[tip + '_L'][0], b, lat))))
    print(name, '%d keys; fin joints ride bend within %.2e; tip pairs mirror within %.2e; bend turns up to %.3f; tip travel %s' % (
        len(times), ride, pair, turned, {k: round(v, 4) for k, v in travel.items() if k.startswith(('fin_a', 'fin_b'))}))
"

echo "## Non-quadruped control: the unfinned swimmer"
py "
ro, rp = rest('ro.json'), rest('rp.json'); po, pp = parents('$O'), parents('$P')
same = [k for k in rp if norm(sub(ro[k], rp[k])) > 1e-12]
print('generated bones', len(rp), 'finned bones', len(ro), '; moved by the fins:', {k: '%.1e' % norm(sub(ro[k], rp[k])) for k in same})
print('parents of generated nodes unchanged:', all(po[k] == v for k, v in pp.items()), '; clips', clips('$P'), clips('$O'))
"
echo "quadruped, native core, moth, ray and the version 1 swimmer: cargo test --test rig_controls (pinned at 8ddfcfd)"

echo "## Reparent keeps world rest"
REV=$("$G" rig resolve offset.json | field 'd["revision"]' | tr -d '"')
echo '[{"op":"reparent","joint":"fin_b","parent":"fin"}]' > reparent.json
"$G" rig resolve offset.json --ops reparent.json --revision "$REV" --out reparented.json > reparent_preview.json
field '{"applicable": d["applicable"], "change": {k: d["changes"][0].get(k) for k in ("op","joints","before","after","keep")}, "reach": {k: d["changes"][0]["reach"].get(k) for k in ("descendants","tracks","constraints")}}' < reparent_preview.json
"$G" rig resolve reparented.json > rr.json
py "
import json
a, b = rest('ro.json'), rest('rr.json'); d = {k: norm(sub(a[k], b[k])) for k in a}
print('max world rest change %.2e over %d joints other than sail; sail (voxel-centroid pivot) %.2e' % (max(v for k, v in d.items() if k != 'sail'), len(a) - 1, d['sail']))
j = next(x for x in json.load(open('reparented.json'))['skeleton']['joints'] if x['id'] == 'fin_b'); print('fin_b now', j)
"

echo "## Mirrored asymmetric hinge at both extremes (rig reach)"
for v in min max; do
  echo "{\"angles\": {\"arm_tip_L\": \"$v\", \"arm_tip_R\": \"$v\"}}" > pose_$v.json
  "$G" rig reach arm.json --spec pose_$v.json > reach_$v.json
done
echo '{"angles": {}}' > pose_rest.json; "$G" rig reach arm.json --spec pose_rest.json > reach_rest.json
"$G" describe arm.json > da.json
py "
import json
st = json.load(open('da.json'))['frames']['stations'][1]; n = st['lateral']
rest_ = json.load(open('reach_rest.json'))['positions']
for v in ('min', 'max'):
    r = json.load(open('reach_%s.json' % v)); p = r['positions']
    c = scale(add(p['arm_L'], p['arm_R']), 0.5)
    print(v, [(a['joint'], round(a['degrees'], 6), a['clamped']) for a in r['angles']],
          '; arm_end_R vs local mirror of arm_end_L %.2e' % norm(sub(p['arm_end_R'], reflect(p['arm_end_L'], c, n))),
          '; arm_end_L moved %.4f from rest' % norm(sub(p['arm_end_L'], rest_['arm_end_L'])))
"
echo "baked limit poses after reimport: cargo test --test skeleton_v3 mirrored_asymmetric_hinge_poses_mirror_images_at_both_extremes"

echo "## Unreachable target: finite, bounded"
"$G" rig reach tail.json --spec pose_rest.json > tail_rest.json
py "
import json
p = json.load(open('tail_rest.json'))['positions']
json.dump({'from': 'tail0', 'to': 'tail3', 'target': add(p['tail0'], [0, 2.0, 2.0])}, open('far.json', 'w'))
"
"$G" rig reach tail.json --spec far.json | field '{k: d["solves"][0][k] for k in ("solver","residual","converged","reachable","proof","withinSpan","iterations")} | {"activeLimits": d["solves"][0]["activeLimits"], "finite": all(abs(x) < 1e6 for p in d["positions"].values() for x in p)}'

echo "## Atomic failures"
python3 -I - <<'PY'
import json
r = json.load(open("offset.json")); r["skeleton"]["joints"][2]["parent"] = "fin_b"
json.dump(r, open("cyclic.json", "w"), indent=1)
PY
fails cyclic_out/swimmer.glb build cyclic.json --out cyclic_out
echo '[{"op":"reparent","joint":"fin","parent":"fin_a"}]' > cycle_op.json
fails cycle_next.json rig resolve offset.json --ops cycle_op.json --revision "$REV" --out cycle_next.json
python3 -I - <<'PY'
import json
r = json.load(open("offset.json"))
r["motion"]["clips"] = {"flick": {"duration": 1, "tracks": {"bone:fin_mid_L.rotation": [[0, 0, 0, 0], [0.5, 0, 20, 0], [1, 0, 0, 0]]}}}
r["motion"]["include"] = ["swim", "flick"]
json.dump(r, open("clipped.json", "w"), indent=1)
PY
REV2=$("$G" rig resolve clipped.json | field 'd["revision"]' | tr -d '"')
echo '[{"op":"removeJoint","joint":"fin_mid"}]' > orphan_op.json
"$G" rig resolve clipped.json --ops orphan_op.json --revision "$REV2" | field '{"preview applicable": d["applicable"], "tracks": d["changes"][0]["reach"]["tracks"], "diagnostics": [(x["code"], x["path"]) for x in d["diagnostics"]]}'
if "$G" rig resolve clipped.json --ops orphan_op.json --revision "$REV2" --out orphan_next.json >/dev/null 2>err.json; then echo "UNEXPECTED SUCCESS: orphan written"; exit 1; fi
echo "orphaned clip with --out: wrote orphan_next.json: $([ -e orphan_next.json ] && echo yes || echo no), $(field 'd["error"][:60]' < err.json)"

echo "## Strict nested fields (version 2) and the version 1 control"
python3 -I - <<'PY'
import json
r = json.load(open("offset.json")); r["parts"][0]["mount"]["depht"] = 0.15
json.dump(r, open("typo_v2.json", "w"), indent=1)
r = json.load(open("offset.json")); r["skeleton"]["joints"][0]["constraint"] = {"type": "hinge", "axis": [0, 0, 1], "min": -10, "max": 10, "refrence": 0}
json.dump(r, open("typo_joint.json", "w"), indent=1)
r = json.load(open("offset.json")); r["version"] = 1; del r["skeleton"]; del r["spine"][1]["x"]; r["parts"][0]["mount"]["depht"] = 0.15
json.dump(r, open("typo_v1.json", "w"), indent=1)
PY
fails typo_out/swimmer.glb build typo_v2.json --out typo_out
fails typo_joint_out/swimmer.glb build typo_joint.json --out typo_joint_out
"$G" rig resolve typo_v1.json | field '{"version 1": [(w["code"], w["path"]) for w in d.get("warnings", [])]}'
echo "recognised generator params (the sail's prims chain and shapes) build in every case above; catalog params: cargo test --test skeleton_v3 version_2_rejects_unknown_nested_fields_at_their_pointer"

echo "## Review fixes on f832eed"
echo "### Version 1 paired library tips keep their fit (control pinned at 5af4a80: cargo test --test rig_controls version_1_paired_library_tips_keep_their_fit_and_geometry)"
CTRL=$ROOT/rust/crates/gb-tools/tests/fixtures/rig_controls/tip_pair_v1.recipe.json
"$G" rig resolve "$CTRL" | field '[(f["uid"], f["sizeFrom"], f["socketRadius"]["used"]) for f in d["fits"] if f["uid"].endswith(".tip")]'
echo "### Nested params: version 2 refuses at the pointer, version 1 keeps its outcome"
python3 -I - "$CTRL" <<'PY'
import json, sys
base = json.load(open(sys.argv[1]))
def save(name, v, edit):
    r = json.loads(json.dumps(base)); r["version"] = v; edit(r); json.dump(r, open(name, "w"), indent=1)
sail = lambda extra, shape: {"uid": "sail", "part": "prims", "mount": {"bind": ["r3", "r4", 1], "theta": 90, "depth": 0.15},
    "params": dict({"chain": [[0, 0, 0], [0, 0.1, 0]], "shapes": [dict({"type": "cone", "a": [0, 0, 0], "b": [0, 0.1, 0], "r": [0.03, 0.01]}, **shape)]}, **extra)}
cases = {
    "tip": lambda r: r["limbs"][0]["tip"].__setitem__("params", {"lenght": 1}),
    "prims": lambda r: r["parts"].append(sail({"lenght": 1}, {})),
    "shape": lambda r: r["parts"].append(sail({}, {"radus": 1})),
    "native": lambda r: r["limbs"].__setitem__(0, {"uid": "fore", "generator": "leg_digitigrade", "role": "foreleg",
        "mount": {"bind": ["r0", "r1", 0.8], "theta": -27, "depth": 0.8}, "params": {"lenght": 1}}),
}
for n, e in cases.items():
    for v in (1, 2): save(f"np_{n}_v{v}.json", v, e)
PY
for n in tip prims shape native; do
  fails np_${n}_v2/creature.glb build np_${n}_v2.json --out np_${n}_v2
  if "$G" rig resolve np_${n}_v1.json > np_v1.json 2>err.json; then printf 'version 1 %s: loads, ' $n; field '[(w["code"], w["path"]) for w in d.get("warnings", [])]' < np_v1.json
  else printf 'version 1 %s: refused as before, ' $n; field '{k: d["diagnostic"][k] for k in ("code","path")}' < err.json; fi
done
echo "### A world-preserving reparent keeps both sides or refuses"
python3 -I - <<'PY'
import json
for n, x in (("wing_bent", 0.35), ("wing_straight", None)):
    r = json.load(open("offset.json" if x else "control.json"))
    r["skeleton"]["joints"] += [
        {"id": "wing", "parent": "chest", "at": [0.1, 0.06, -0.04], "rotate": [10, 20, -15], "mirror": True, "radius": 0.02},
        {"id": "wing_tip", "parent": "wing", "at": [0.08, 0, 0.02], "rotate": [10, 0, 0], "radius": 0.012}]
    json.dump(r, open(n + ".json", "w"), indent=1)
json.dump([{"op": "reparent", "joint": "wing", "parent": "pelvis"}], open("wing_op.json", "w"))
json.dump([{"op": "reparent", "joint": "wing", "parent": "pelvis", "allowMove": True}], open("wing_allow.json", "w"))
PY
RB=$("$G" rig resolve wing_bent.json | field 'd["revision"]' | tr -d '"'); RS=$("$G" rig resolve wing_straight.json | field 'd["revision"]' | tr -d '"')
fails wing_bent_next.json rig resolve wing_bent.json --ops wing_op.json --revision "$RB" --out wing_bent_next.json
"$G" rig resolve wing_bent.json --ops wing_allow.json --revision "$RB" | field '{"allowMove applicable": d["applicable"], "moved": [(m["joint"], round(m["distance"], 4)) for m in d["changes"][0]["moved"]]}'
"$G" rig resolve wing_straight.json --ops wing_op.json --revision "$RS" --out wing_straight_next.json > /dev/null
"$G" rig resolve wing_straight.json > ws0.json; "$G" rig resolve wing_straight_next.json > ws1.json
py "
import json
a, b = rest('ws0.json'), rest('ws1.json'); fa = {j['bone']: j for j in json.load(open('ws0.json'))['bones']}
print('straight trunk, same plane: max wing rest change %.1e over %s' % (max(norm(sub(a[k], b[k])) for k in a if k.startswith('wing')), sorted(k for k in a if k.startswith('wing'))))
"
echo "### Deformation declarations are live references"
python3 -I - <<'PY'
import json
r = json.load(open("offset.json"))
r["skeleton"]["joints"] += [{"id": "crest", "parent": "chest", "at": [0.02, 0.1, -0.05], "radius": 0.02},
    {"id": "crest_tip", "parent": "crest", "at": [0, 0.08, 0.03], "radius": 0.012}]
r["expectations"] = {"deformations": [{"clip": "swim", "bone": "crest_tip", "region": {"center": [0, 0.5, 0], "radius": 0.02}, "kind": "fold", "limit": 0.01}]}
json.dump(r, open("deform.json", "w"), indent=1)
json.dump([{"op": "removeJoint", "joint": "crest_tip"}], open("deform_op.json", "w"))
json.dump([{"op": "removeJoint", "joint": "crest_tip", "remap": {"crest_tip": "crest"}}], open("deform_remap.json", "w"))
PY
RD=$("$G" rig resolve deform.json | field 'd["revision"]' | tr -d '"')
"$G" rig resolve deform.json --ops deform_op.json --revision "$RD" | field '{"applicable": d["applicable"], "diagnostics": [(x["code"], x["path"]) for x in d["diagnostics"]]}'
if "$G" rig resolve deform.json --ops deform_op.json --revision "$RD" --out deform_next.json >/dev/null 2>&1; then echo "UNEXPECTED SUCCESS"; exit 1; fi
echo "without remap, wrote deform_next.json: $([ -e deform_next.json ] && echo yes || echo no)"
"$G" rig resolve deform.json --ops deform_remap.json --revision "$RD" --out deform_next.json | field '{"applicable": d["applicable"], "remapped": d["changes"][0]["remapped"]}'
echo "remapped bone: $(field 'd["expectations"]["deformations"][0]["bone"]' < deform_next.json)"

echo "## Review fixes on 23db526"
echo "### A remap applies before the candidate is laid out again (cargo test --test skeleton_v3 removing_a_joint_a_part_follows_applies_the_remap_first)"
python3 -I - <<'PY'
import json
r = json.load(open("offset.json"))
r["parts"].append({"uid": "web", "part": "prims", "params": {"joints": ["fin_L", "fin_mid_L", "fin_a_L"],
    "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0.2, -0.07, 0.05], "r": [0.02, 0.01]}]}})
json.dump(r, open("web.json", "w"), indent=1)
json.dump([{"op": "removeJoint", "joint": "fin_mid"}], open("web_op.json", "w"))
json.dump([{"op": "removeJoint", "joint": "fin_mid", "remap": {"fin_mid_L": "fin_b_L"}}], open("web_remap.json", "w"))
PY
RW=$("$G" rig resolve web.json | field 'd["revision"]' | tr -d '"')
fails web_next.json rig resolve web.json --ops web_op.json --revision "$RW" --out web_next.json
"$G" rig resolve web.json --ops web_remap.json --revision "$RW" --out web_next.json | field '{"applicable": d["applicable"], "remapped": d["changes"][0]["remapped"], "moved": d["changes"][0].get("moved")}'
echo "part joints: $(field 'd["parts"][1]["params"]["joints"]' < web_next.json)"
printf 'written recipe builds: '; build web_next.json web_build
echo "### Reach: proven, unreachable and inconclusive solves"
"$G" rig reach arm.json --spec pose_rest.json > arm_rest.json
echo '{"angles": {"arm_tip_L": 20}}' > arm_20.json; "$G" rig reach arm.json --spec arm_20.json > arm_posed.json
echo '{"angles": {"tail1": 10, "tail2": 10}}' > tail_10.json; "$G" rig reach tail.json --spec tail_10.json > tail_posed.json
py "
import json
p = json.load(open('arm_rest.json'))['positions']; q = json.load(open('arm_posed.json'))['positions']
t = json.load(open('tail_posed.json'))['positions']
arm = lambda target, solver: {'from': 'arm_L', 'to': 'arm_end_L', 'target': target, 'solver': solver}
d = sub(p['arm_tip_L'], p['arm_L'])
for n, s in (('reachable', arm(q['arm_end_L'], 'auto')), ('near', arm(add(p['arm_L'], scale(d, 0.2)), 'auto')),
             ('near_iterative', arm(add(p['arm_L'], scale(d, 0.2)), 'iterative')), ('far', arm(add(p['arm_L'], scale(d, 10.0)), 'auto')),
             ('short_budget', {'from': 'tail0', 'to': 'tail3', 'target': t['tail3'], 'iterations': 1})):
    json.dump(s, open('solve_%s.json' % n, 'w'))
"
for n in reachable near near_iterative far short_budget; do
  printf '%s: ' $n; "$G" rig reach $( [ $n = short_budget ] && echo tail.json || echo arm.json ) --spec solve_$n.json | field '{k: d["solves"][0][k] for k in ("solver","converged","reachable","proof","withinSpan","distance","reachRange","residual","iterations")}'
done

echo "## Skeleton-only draft and runtime report"
"$G" rig inspect arm.json --out inspect --top 1 | field '{"limitSheet": d["limitSheet"].split("/")[-1], "limits": [(l["joint"], l["kind"], l.get("min"), l.get("max")) for l in d["limits"]], "reproduces": d["runtime"]["reproduces"], "recipeOnly": d["runtime"]["recipeOnly"]}'
echo "local-frame library tips, children and capability frames: cargo test --test skeleton_v3 library_tips_children_and_capability_frames_mirror_locally"
