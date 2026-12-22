#!/usr/bin/env bash
# Phase 4 evidence for docs/construction-roadmap.md.
# Usage: rust/tools/phase4_evidence.sh GLOBBERATOR_BINARY WORK_DIR
#
# Runs the phase 4 tests with their scratch directories inside WORK_DIR,
# so every export they assert on stays there. Then it decodes those exact
# GLBs and reports with the Python standard library, prints the
# measurements in docs/construction-evidence/phase-4.md and renders the
# reimported membrane slice on every LOD at rest, folded and extended.
# Exits non-zero on the first failure.
set -euo pipefail
G=$(realpath "$1"); W=$2
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
if [ -e "$W" ] && [ -n "$(ls -A "$W")" ]; then echo "choose a new or empty WORK_DIR: $W" >&2; exit 2; fi
mkdir -p "$W/t"; W=$(realpath "$W"); cd "$W"
echo "checkout: $(git -C "$ROOT" rev-parse --short HEAD)"

TESTS="membrane_v4 volumes_v4 attachments_v4 transfer_v4 components_v4 exit_v4"
args=(); for t in $TESTS; do args+=(--test "$t"); done
TMPDIR="$W/t" cargo test --manifest-path "$ROOT/rust/Cargo.toml" --locked --release -p gb-tools "${args[@]}" -- --test-threads 2 --nocapture > tests.log 2>&1 \
  || { grep -E "^test |panicked" tests.log; echo "phase 4 tests failed; see $W/tests.log"; exit 1; }
grep -oE "^test [a-z0-9_]+ \.\.\. ok$" tests.log | sort
echo "tests: $(grep -cE '^test [a-z0-9_]+ \.\.\. ok$' tests.log) passed"
echo
echo "== Measured inside the tests =="
grep -oE "evidence: .*" tests.log | sed 's/^evidence: //' | sort

cat > lib.py <<'PY'
import json, struct, glob, os
def one(pattern):
    found = sorted(glob.glob(os.path.join("t", pattern)))
    assert len(found) == 1, (pattern, found)
    return found[0]
def glb(path):
    b = open(path, "rb").read(); n = struct.unpack("<I", b[12:16])[0]
    j = json.loads(b[20:20 + n]); o = 20 + n; m = struct.unpack("<I", b[o:o + 4])[0]
    return j, b[o + 8:o + 8 + m]
FMT = {5126: ("f", 4), 5125: ("I", 4), 5123: ("H", 2), 5121: ("B", 1)}
def accessor(j, bin_, k):
    a = j["accessors"][k]; v = j["bufferViews"][a["bufferView"]]; at = v.get("byteOffset", 0) + a.get("byteOffset", 0)
    w = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}[a["type"]]
    f, size = FMT[a["componentType"]]; stride = v.get("byteStride", size * w)
    return [struct.unpack("<%d%s" % (w, f), bin_[at + stride * i: at + stride * i + size * w]) for i in range(a["count"])]
def qmat(q):
    x, y, z, w = q
    return [[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
            [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
            [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]]
def world(path, clip=None, t=0.0):
    """World position and axes of every node at a key time of a clip."""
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
def skinned(path):
    """Per skinned mesh (one per game LOD): name, positions, joints, weights, region names, triangles; and the joint names and binds."""
    j, bin_ = glb(path); nodes = j["nodes"]; s = j["skins"][0]
    names = [nodes[k]["name"] for k in s["joints"]]
    binds = []
    for f in accessor(j, bin_, s["inverseBindMatrices"]):
        assert max(abs(f[c * 4 + r] - (r == c)) for r in range(3) for c in range(3)) < 1e-6, "bind has a rotation"
        binds.append([-f[12], -f[13], -f[14]])
    regions = j["scenes"][0]["extras"]["globberator"]["regions"]; out = []
    for n in nodes:
        if "skin" not in n or "mesh" not in n: continue
        p = j["meshes"][n["mesh"]]["primitives"][0]; a = p["attributes"]
        idx = [i[0] for i in accessor(j, bin_, p["indices"])]
        out.append({"name": n["name"], "pos": accessor(j, bin_, a["POSITION"]), "joints": accessor(j, bin_, a["JOINTS_0"]),
            "weights": accessor(j, bin_, a["WEIGHTS_0"]), "region": [regions[round(r[0])] for r in accessor(j, bin_, a["_REGION"])],
            "tris": [idx[i:i + 3] for i in range(0, len(idx), 3)]})
    return names, binds, out
def posed(names, binds, m, v, w):
    out = [0.0, 0.0, 0.0]
    for c in range(4):
        wt = m["weights"][v][c]
        if wt <= 0: continue
        k = m["joints"][v][c]; p, R = w[names[k]]; d = [m["pos"][v][a] - binds[k][a] for a in range(3)]
        for r in range(3): out[r] += wt * (p[r] + sum(R[r][c2] * d[c2] for c2 in range(3)))
    return out
sub = lambda a, b: [x - y for x, y in zip(a, b)]
dot = lambda a, b: sum(x * y for x, y in zip(a, b))
norm = lambda a: dot(a, a) ** 0.5
def seg_point(p, a, b, c):
    """Distance from p to triangle abc (closest point by barycentric clamping)."""
    ab, ac, ap = sub(b, a), sub(c, a), sub(p, a)
    d1, d2 = dot(ab, ap), dot(ac, ap)
    if d1 <= 0 and d2 <= 0: return norm(ap)
    bp = sub(p, b); d3, d4 = dot(ab, bp), dot(ac, bp)
    if d3 >= 0 and d4 <= d3: return norm(bp)
    vc = d1 * d4 - d3 * d2
    if vc <= 0 and d1 >= 0 and d3 <= 0: v = d1 / (d1 - d3); return norm(sub(p, [a[i] + v * ab[i] for i in range(3)]))
    cp = sub(p, c); d5, d6 = dot(ab, cp), dot(ac, cp)
    if d6 >= 0 and d5 <= d6: return norm(cp)
    vb = d5 * d2 - d1 * d6
    if vb <= 0 and d2 >= 0 and d6 <= 0: w = d2 / (d2 - d6); return norm(sub(p, [a[i] + w * ac[i] for i in range(3)]))
    va = d3 * d6 - d5 * d4
    if va <= 0 and (d4 - d3) >= 0 and (d5 - d6) >= 0:
        w = (d4 - d3) / ((d4 - d3) + (d5 - d6)); return norm(sub(p, [b[i] + w * (c[i] - b[i]) for i in range(3)]))
    den = 1 / (va + vb + vc); v, w = vb * den, vc * den
    return norm(sub(p, [a[i] + ab[i] * v + ac[i] * w for i in range(3)]))
PY
py() { PYTHONPATH="$W" python3 -c "from lib import *; $1"; }

echo
echo "== Membrane slice: the reimported skin of every game LOD at rest, folded, extended and mid-swim =="
SLICE=$(PYTHONPATH="$W" python3 -c 'from lib import *; print(one("gb-v4-membrane-slice-*"))')
py "
import json
g = '$SLICE/out/swimmer.glb'; rep = json.load(open('$SLICE/out/swimmer.report.json'))
names, binds, meshes = skinned(g)
start = world(g, 'spread', 0.0)
poses = [('rest', start), ('fold', world(g, 'spread', 0.5)), ('extend', world(g, 'spread', 1.0)), ('swim', world(g, 'swim', key) if False else None)]
import lib
j, b = glb(g); swim = next(a for a in j['animations'] if a['name'] == 'swim')
ts = sorted({round(t[0], 6) for s in swim['samplers'] for t in accessor(j, b, s['input'])})
poses[3] = ('swim', world(g, 'swim', min(ts, key=lambda t: abs(t - 0.45))))
print('clips', [a['name'] for a in j['animations']], 'meshes', [m['name'] for m in meshes])
for m in rep['membranes']:
    print(m['name'], 'pass', m['pass'], 'anchors', len(m['anchors']), 'maxRootGap %.5f' % m['maxRootGap'], 'maxBow %.4f' % m['maxBow'],
          'samples', {c: m['clips'][c]['samples'] for c in m['clips']})
print('LOD  pose    side  webVerts  maxAnchorToWeb  maxAnchorToFin  tipGap  webToTipMid')
for m in meshes:
    for label, w in poses:
        for side in ('_L', '_R'):
            web = [v for v in range(len(m['pos'])) if m['region'][v] == 'web' + side]
            fin = [v for v in range(len(m['pos'])) if m['region'][v] == 'fin' + side]
            P = {v: posed(names, binds, m, v, w) for v in web + fin}
            aw = af = 0.0
            for jn in ('fin_a', 'fin_a_tip', 'fin_b', 'fin_b_tip'):
                p = w[jn + side][0]
                aw = max(aw, min(norm(sub(P[v], p)) for v in web)); af = max(af, min(norm(sub(P[v], p)) for v in fin))
            ta, tb = w['fin_a_tip' + side][0], w['fin_b_tip' + side][0]
            mid = [(x + y) / 2 for x, y in zip(ta, tb)]
            tri = [t for t in m['tris'] if all(m['region'][i] == 'web' + side for i in t)]
            to_web = min(seg_point(mid, P[t[0]], P[t[1]], P[t[2]]) for t in tri)
            print('%s %-7s %s %5d %15.4f %15.4f %7.4f %12.4f' % (m['name'][-4:], label, side, len(web), aw, af, norm(sub(ta, tb)), to_web))
"
mkdir -p renders
for lod in 0 1 2; do
  "$G" render --glb "$SLICE/out/swimmer.glb" --lod $lod --out "renders/lod$lod" --views top --clip spread --frames 6 > "renders/lod$lod.json"
done
echo "renders: $W/renders/lod{0,1,2}: spread every 0.25 s, folded at 0.5 and extended at 1.0"
OVER=$(PYTHONPATH="$W" python3 -c 'from lib import *; print(one("gb-v4-membrane-overfold-*"))')
py "
import json
rep = json.load(open('$OVER/out/swimmer.report.json'))
for m in rep['membranes']:
    f = [f for c in m['clips'].values() for f in c['faults']][:1]
    print('overfold', m['name'], 'pass', m['pass'], f)
print('connections failed', rep['connections']['failed'])
"

echo
echo "== Attachments: each connection on every LOD, and the broken cases =="
ATT=$(PYTHONPATH="$W" python3 -c 'from lib import *; print(one("gb-v4-attachments-[0-9]*"))')
TEAR=$(PYTHONPATH="$W" python3 -c 'from lib import *; print(one("gb-v4-attachments-tear-*"))')
py "
import json, os
base = json.load(open('$ATT/base/swimmer.report.json'))
for c in base['connections']['connections']:
    if c.get('membrane'): print('%-9s seam     rails: maxRootGap %.5f pass %s' % (c['name'], c['maxRootGap'], c['pass'])); continue
    cells = []
    for l in c['lods']:
        if c['mode'] == 'weld': cells.append('shared %d seamTear %s' % (l['sharedTriangles'], l.get('seamTear')))
        elif c['mode'] == 'overlap': cells.append('max %.4f/%.4f' % (l['maxDistance'], l['tolerance']))
        else: cells.append('min %.4f shared %d' % (l['minDistance'], l['sharedTriangles']))
    print('%-9s %-7s %-8s declared %-5s %s' % (c['name'], c['mode'], c['kind'], c['declared'], ' | '.join(cells)))
cases = [os.path.join('$ATT', d) for d in sorted(os.listdir('$ATT')) if d != 'base' and os.path.isdir(os.path.join('$ATT', d))] + ['$TEAR/torn']
for d in cases:
    r = json.load(open(os.path.join(d, 'swimmer.report.json'))); conns = r['connections']
    bad = [(c['name'], sorted({f['code'] for f in c['faults']}), sorted({f.get('lod', '')[-4:] for f in c['faults']}), next((f.get('clip') for f in c['faults'] if f.get('clip')), None), c['path'])
           for c in conns['connections'] if not c['pass'] and c['declared']]
    print(os.path.basename(d), '->', bad)
"
# Crossed membrane rails are refused at rest, before anything is written.
"$G" check "$ATT/crossed.json" --out crossed > /dev/null 2> crossed.err && { echo "UNEXPECTED SUCCESS: crossed rails"; exit 1; }
printf 'crossed-rails -> wrote: %s, ' "$([ -e crossed/swimmer.glb ] && echo yes || echo no)"
python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1]))["diagnostic"]; print({k: d[k] for k in ("code","path","id")})' crossed.err

echo
echo "== Weight transfer =="
TR=$(PYTHONPATH="$W" python3 -c 'from lib import *; print(one("gb-v4-transfer-[0-9]*"))')
py "
import json
for mode in ('proximity', 'connected'):
    r = json.load(open('$TR/%s/swimmer.report.json' % mode))['skinTransfer']
    print(mode, 'pruned', r['pruned'], 'lost', [l for l in r['lost'] if {l['region'], l['from']} == {'barbel_a', 'barbel_b'}])
    names, binds, meshes = skinned('$TR/%s/swimmer.glb' % mode)
    for m in meshes:
        worst = max(sum(m['weights'][v][c] for c in range(4) if names[m['joints'][v][c]].startswith('barbel_b')) for v in range(len(m['pos'])) if m['region'][v] == 'barbel_a')
        print('  ', m['name'], 'largest barbel_b weight on a barbel_a vertex %.4f' % worst)
base = json.load(open('$TR/../' + [d for d in __import__('os').listdir('t') if d.startswith('gb-v4-transfer-default')][0] + '/a/swimmer.report.json'))['skinTransfer']
print('base slice beyondRoot', base['beyondRoot'])
"

echo
echo "== Exit: swap the claw pair's tip =="
EX=$(PYTHONPATH="$W" python3 -c 'from lib import *; print(one("gb-v4-exit-swap-*"))')
py "
import json
a, b = '$EX/before/swimmer.glb', '$EX/after/swimmer.glb'
wa, wb = world(a), world(b)
kept = [n for n in wa if n and n in wb and not n.startswith('claw') and not n.startswith('Swimmer')]
print('bones kept', len(kept), 'max rest move %.2e' % max(norm(sub(wa[n][0], wb[n][0])) for n in kept))
print('claw bones before', sorted(n for n in wa if n and n.startswith('claw')), 'after', sorted(n for n in wb if n and n.startswith('claw')))
print('surfaces: see the exit lines under \'Measured inside the tests\'')
"

echo
echo "== Catalog audit, all 328 families =="
"$G" catalog audit --seed 55 > audit.json
python3 -I - <<'PY'
import json, collections
a = json.load(open("audit.json"))
rows = a["rows"]
print("families", a["families"], "implemented", a["implemented"], "counts", a["counts"], "geometryCases", a["geometryCases"])
print("attachment", dict(collections.Counter(r["attachment"] for r in rows)))
print("placements", sum(len(r["placements"]) for r in rows), "native exports", sum(1 for r in rows if r["nativeExport"]),
      "negative pairs", len(a["negativePairs"]), sorted({p["code"] for p in a["negativePairs"]}))
PY
echo "audit: $W/audit.json (compare rows with the same command at the previous handoff)"
