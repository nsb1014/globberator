#!/usr/bin/env bash
# Phase 5 evidence for docs/construction-roadmap.md.
# Usage: rust/tools/phase5_evidence.sh GLOBBERATOR_BINARY WORK_DIR
#
# Runs the phase 5 tests with their scratch directories inside WORK_DIR, so
# every export they assert on stays there. Then it decodes those exact GLBs
# with the Python standard library, prints the measurements in
# docs/construction-evidence/phase-5.md and writes the sculpt preview sheets.
# The fine-detail checkpoint is reported in its own section.
# Exits non-zero on the first failure.
set -euo pipefail
G=$(realpath "$1"); W=$2
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
if [ -e "$W" ] && [ -n "$(ls -A "$W")" ]; then echo "choose a new or empty WORK_DIR: $W" >&2; exit 2; fi
mkdir -p "$W/t"; W=$(realpath "$W"); cd "$W"
echo "checkout: $(git -C "$ROOT" rev-parse --short HEAD)"

run_tests() {
  local log=$1; shift
  local args=(); for t in "$@"; do args+=(--test "$t"); done
  TMPDIR="$W/t" cargo test --manifest-path "$ROOT/rust/Cargo.toml" --locked --release -p gb-tools "${args[@]}" -- --test-threads 2 --nocapture > "$log" 2>&1 \
    || { grep -E "^test |panicked" "$log"; echo "tests failed; see $W/$log"; exit 1; }
  grep -oE "^test [a-z0-9_]+ \.\.\. ok$" "$log" | sort
  echo "tests: $(grep -cE '^test [a-z0-9_]+ \.\.\. ok$' "$log") passed"
  echo
  echo "-- Measured inside the tests --"
  grep -oE "evidence: .*" "$log" | sed 's/^evidence: //' | sort
}

echo "== Sculpt stack on the swimmer slice =="
run_tests tests.log sculpt_v5 sculpt_review_v5

cat > lib.py <<'PY'
import json, struct, glob, os, hashlib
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
def lods(path):
    """Per skinned mesh (one per game LOD): name, positions and region names."""
    j, bin_ = glb(path); regions = j["scenes"][0]["extras"]["globberator"]["regions"]; out = []
    for n in j["nodes"]:
        if "skin" not in n or "mesh" not in n: continue
        a = j["meshes"][n["mesh"]]["primitives"][0]["attributes"]
        out.append({"name": n["name"], "pos": accessor(j, bin_, a["POSITION"]),
                    "region": [regions[round(r[0])] for r in accessor(j, bin_, a["_REGION"])]})
    return out
def sha(path): return hashlib.sha256(open(path, "rb").read()).hexdigest()[:12]
def key(p): return tuple(round(x * 1e5) for x in p)
def changed(a, b):
    """Per region of mesh a: vertices whose exported position is not a position of mesh b, and all vertices."""
    known = {key(p) for p in b["pos"]}; out = {}
    for p, r in zip(a["pos"], a["region"]):
        c = out.setdefault(r, [0, 0]); c[1] += 1
        if key(p) not in known: c[0] += 1
    return out
PY
py() { PYTHONPATH="$W" python3 -c "from lib import *; $1"; }

echo
echo "== Byte identity: bounded, dense, disabled and off =="
DENSE=$(PYTHONPATH="$W" python3 -c 'from lib import *; print(one("gb-v5-sculpt-dense-*"))')
py "
import json
for n in ('base', 'bounded', 'dense', 'disabled', 'stack_off'):
    g = '$DENSE/%s/swimmer.glb' % n
    s = json.load(open('$DENSE/%s/swimmer.report.json' % n)).get('sculpt') or {}
    cells = sum(a['visited'] for a in s.get('applied', []))
    print('%-9s sha256 %s  mode %-7s ops applied %d  cells visited %d' % (n, sha(g), s.get('mode', '-'), len(s.get('applied', [])), cells))
"

echo
echo "== Decoded exports: vertices off the unsculpted positions, by region and LOD =="
PROT=$(PYTHONPATH="$W" python3 -c 'from lib import *; print(one("gb-v5-sculpt-protect-*"))')
py "
base = lods('$PROT/base/swimmer.glb')
for name in ('sculpted', 'unprotected'):
    m = lods('$PROT/%s/swimmer.glb' % name)
    print(name)
    for a, b in zip(m, base):
        c = changed(a, b)
        print('  %s %s' % (a['name'][-4:], '  '.join('%s %d/%d' % (r, c[r][0], c[r][1]) for r in sorted(c))))
print('applied stack == authored stack:', sha('$PROT/applied/swimmer.glb') == sha('$PROT/sculpted/swimmer.glb'))
"
echo "(LOD1 and LOD2 are reduced, so any change on the body moves vertices everywhere on them; LOD0 is unreduced.)"

echo
echo "== Envelope round the crest (the phase 4 deferral) =="
ENV=$(PYTHONPATH="$W" python3 -c 'from lib import *; print(one("gb-v5-sculpt-envelope-*"))')
py "
import json
def pieces(path, region):
    j, bin_ = glb(path); out = []
    for n in j['nodes']:
        if 'skin' not in n or 'mesh' not in n: continue
        p = j['meshes'][n['mesh']]['primitives'][0]
        m = [x for x in lods(path) if x['name'] == n['name']][0]
        idx = [i[0] for i in accessor(j, bin_, p['indices'])]
        par = {}
        def f(x):
            while par.setdefault(x, x) != x: par[x] = par[par[x]]; x = par[x]
            return x
        for t in range(0, len(idx), 3):
            tri = idx[t:t + 3]
            if all(m['region'][i] == region for i in tri):
                ks = [key(m['pos'][i]) for i in tri]
                for k in ks[1:]: par[f(k)] = f(ks[0])
        out.append(len({f(k) for k in list(par)}))
    return out
print('crest pieces per LOD: bumps', pieces('$ENV/bumps/swimmer.glb', 'crest'), '-> enveloped', pieces('$ENV/enveloped/swimmer.glb', 'crest'))
r = json.load(open('$ENV/enveloped/swimmer.report.json')); rep = r['sculpt']['repair']
print('repair pass', rep['pass'], 'moved', rep['movedVertices'], 'regions', sorted(rep['regions']), 'topology', rep['topology'])
"

echo
echo "== Seam fault: deep pinch at barbel_b's root =="
SEAM=$(PYTHONPATH="$W" python3 -c 'from lib import *; print(one("gb-v5-sculpt-seam-*"))')
py "
import json
for n in ('pinched', 'gentle'):
    r = json.load(open('$SEAM/%s/swimmer.report.json' % n))
    rep = r['sculpt']['repair']
    print(n, 'strength', json.load(open('$SEAM/%s.json' % n))['sculpt']['ops'][0]['strength'], 'repair pass', rep['pass'])
    for f in rep['faults']:
        print('   ', f['code'], f['op'], f['path'], {k: f[k] for k in ('pieces', 'bounds') if k in f}, 'suggest', f['suggest'])
    for c in r['connections']['connections']:
        if c.get('sculpt'):
            print('    connection', c['name'], sorted({f['code'] for f in c['faults']}), 'lods', sorted({f.get('lod', '')[-4:] for f in c['faults']}),
                  'ops', [o['name'] for o in c['sculpt']['ops']], 'moved', [(m['region'], m['bounds']) for m in c['sculpt']['moved']])
run = json.load(open('$SEAM/run/run.json'))
print('run:', [(c['id'], c['note'], c['status'], c.get('sculpt', {}).get('pass') if isinstance(c.get('sculpt'), dict) else None) for c in run['candidates']], 'accepted', run['accepted'])
"

echo
echo "== Preview sheets =="
"$G" sculpt list "$PROT/sculpted.json" > list.json
python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); [print("%-12s %-8s %s frame %s box %s" % (o["name"], o["op"], o["path"], o["frame"] and [round(x,3) for x in o["frame"]], [[round(x,3) for x in b] for b in o["bounds"]])) for o in d["ops"]]' list.json
"$G" sculpt preview "$PROT/sculpted.json" --out preview > preview.json
python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print("max displacement", d["maxDisplacement"]); [print("  %-12s %.4f" % (o["name"], o["maxDisplacement"])) for o in d["ops"]]' preview.json
echo "sheets: $W/preview (op_*.png, displacement_*.png)"

echo
echo "== Fine-detail checkpoint (time-boxed; reported separately) =="
run_tests checkpoint.log sculpt_detail_checkpoint
