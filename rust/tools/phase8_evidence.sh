#!/usr/bin/env bash
# Phase 8 evidence for docs/construction-roadmap.md.
# Usage: rust/tools/phase8_evidence.sh GLOBBERATOR_BINARY WORK_DIR
#
# Runs the phase 8 tests with their scratch directories inside WORK_DIR, then
# reads the harness back through the command line: the frozen series, the
# scorer on the stock quadruped (a probe, not a baseline), the run pack
# `benchmark prepare` hands over, and the two dev-only pilots with each edit
# timed from recipe change to a usable preview. Nothing it writes is committed.
# No agent runs here: the unattended benchmark stays pinned to the model in
# docs/benchmarks/rules.json. Exits non-zero on the first failure.
set -euo pipefail
G=$(realpath "$1"); W=$2
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
if [ -e "$W" ] && [ -n "$(ls -A "$W")" ]; then echo "choose a new or empty WORK_DIR: $W" >&2; exit 2; fi
mkdir -p "$W/t"; W=$(realpath "$W"); cd "$W"
echo "checkout: $(git -C "$ROOT" rev-parse --short HEAD)"
py() { python3 -I -c "$1"; }
now() { date +%s.%N; }
since() { py "print(round($(now) - $1, 2))"; }

echo "== Phase 8 tests =="
log=tests.log
TMPDIR="$W/t" cargo test --manifest-path "$ROOT/rust/Cargo.toml" --locked --release -p gb-tools \
  --test benchmark_v8 --test benchmark_rules --test mount_review_v8 --test shape_pilot_v8 -- --test-threads 2 --show-output > "$log" 2>&1 \
  || { grep -E "^test |panicked" "$log"; echo "tests failed; see $W/$log"; exit 1; }
grep -oE "^test [a-z0-9_]+ \.\.\. ok$" "$log" | sort
echo "tests: $(grep -cE '^test [a-z0-9_]+ \.\.\. ok$' "$log") passed"

echo
echo "== The frozen series =="
"$G" benchmark validate --repo "$ROOT" > validate.json
py "
import json
v = json.load(open('validate.json'))
print('series %s ok %s' % (v['series'], v['ok']))
for f in v['files']: print('  %-14s %s frozen %s' % (f['file'], f['sha256'][:16], f['frozen']))
print('briefs:', len(v['briefs']), '| agent', v['agent'], v['effort'], '| errors', v['errors'])
"

echo
echo "== The scorer on the stock quadruped against the cat brief (a probe, not a baseline) =="
"$G" new --out quad.json --template quadruped > /dev/null
"$G" build quad.json --out quad_build --lods 6000,3000,1200 --texture 128 > quad_build.json
mkdir -p probe/cat/delivery
cp "$(py "import json; print(json.load(open('quad_build.json'))['glb'])")" probe/cat/delivery/creature.glb
cp quad.json probe/cat/delivery/recipe.json
cat > probe/cat/run.json <<'EOF'
{"brief": "cat", "kind": "first", "outcome": "completed", "engine_revision": "probe", "library_lock": "probe",
 "agent": {"model": "gpt-6.3-astra", "effort": "medium"}, "assisted_with": []}
EOF
"$G" benchmark score probe/cat --repo "$ROOT" --no-render > score.json
py "
import json
s = json.load(open('score.json'))
a = s['automatic']
print('status', s['status'], '| automatic pass', a['pass'], '| reviewer record', s['review']['state'])
for m in a['measurements']:
    print('  %-18s %-5s value %s range %s tolerance %s' % (m['id'], m['pass'], m['value'], m['range'], m['tolerance']))
print('  actions:', {x['action']: ('plays' if x['pass'] else 'missing') for x in a['actions']})
r = s['recorded']
print('  declared body length %s m, measured %s m (ratio %s)' % (r['scale']['declaredBodyLengthM'], r['scale']['measuredLengthM'], r['scale']['ratio']))
print('  ground contacts also recorded (not gated):', a['measurements'][1]['detail']['recordedNotGated'])
"

echo
echo "== The run pack for one brief =="
"$G" benchmark prepare --repo "$ROOT" --out pack --revision "$(git -C "$ROOT" rev-parse HEAD)" --brief cat --engine "$G" > handoff.json
py "
import json, os
h = json.load(open('handoff.json'))
print('series', h['series'], '| agent', h['agent']['model'], h['agent']['effort'])
print('library lock', h['libraryLock'][:16], '| engine digest', h['engineDigest'][:16])
ctx = sorted(os.path.relpath(os.path.join(d, f), 'pack/cat/workspace') for d, _, fs in os.walk('pack/cat/workspace') for f in fs)
print('context files:', len(ctx))
for banned in ('rust/examples', 'docs/benchmarks', 'docs/construction-evidence', 'docs/construction-roadmap.md', 'work', '.globberator'):
    assert not any(c == banned or c.startswith(banned + '/') for c in ctx), banned
print('excluded paths absent: rust/examples, docs/benchmarks, docs/construction-evidence, the roadmap, work, .globberator')
print('first lines of the instructions:'); print(''.join(open('pack/cat/INSTRUCTIONS.md').readlines()[:6]))
"

echo
echo "== Mounting pilot: a swept library part and a project-local part on one host =="
"$G" new --out host.json --template blank > /dev/null
py "
import json
r = json.load(open('host.json'))
r['parts'] = [{'part': 'unicorn_spiral_horn', 'uid': 'horn', 'surface': 'independent', 'mount': {'bind': ['r0', 'r1', 0.9], 'theta': 90, 'depth': 0.1}}]
json.dump(r, open('one.json', 'w'))
"
"$G" preset derive local-part horn --recipe one.json --project proj --out spur.json > /dev/null
py "
import json
d = json.load(open('spur.json'))
v = d['value']; v['uid'] = 'spur'; v['params'] = {'size': 0.6, 'length': 0.9}; v['mount'] = {'bind': ['r0', 'r1', 0.3], 'theta': 90, 'depth': 0.1}
json.dump(d, open('spur.json', 'w'))
"
"$G" preset apply one.json spur.json --uid spur --out two.json > /dev/null
pilot() { # NAME RECIPE
  mkdir -p "m_$1"; "$G" mount review "$2" horn,spur --out "m_$1" > "m_$1/review.json"
}
t0=$(now); pilot base two.json; echo "review of both parts: $(since $t0) s"
py "
import json
r = json.load(open('m_base/review.json'))
for p in r['parts']:
    s, t = p['seating'], p['tip']
    print('  %-5s shell %s | seated %.3f exposed %.3f depth %.4f | tip %s deg from normal, %s deg elevation, splay %s deg' % (p['uid'], s['separateShell'], s['seatedAreaFraction'], s['exposedAreaFraction'], s['depth'], t['angleFromNormalDeg'], t['elevationDeg'], t['splayFromMidplaneDeg']))
"
ls m_base | grep png | sed 's/^/  cross-section: /'
echo '[{"op":"set","path":"parts.0.inset","value":0.06}]' > e_inset.json
echo '[{"op":"set","path":"parts.0.rot","value":[25,0,0]}]' > e_rot.json
py "
import json
p = json.load(open('two.json'))['parts'][0]
json.dump([{'op': 'set', 'path': 'parts.0', 'value': p}], open('e_undo.json', 'w'))
"
t0=$(now); "$G" apply two.json e_inset.json --out inset.json > /dev/null; pilot inset inset.json; echo "inset edit to preview: $(since $t0) s"
t0=$(now); "$G" apply two.json e_rot.json --out rot.json > /dev/null; pilot rot rot.json; echo "rotation edit to preview: $(since $t0) s"
t0=$(now); "$G" apply inset.json e_undo.json --out undone.json > /dev/null; pilot undone undone.json; echo "undo to preview: $(since $t0) s"
py "
import json
a = json.load(open('two.json')); b = json.load(open('undone.json'))
print('recipe identical after the undo:', a == b)
print('  edit      horn seated  depth   angle from normal  elevation  splay | spur seated (control, not edited)')
for n in ('base', 'inset', 'rot', 'undone'):
    r = {p['uid']: p for p in json.load(open('m_%s/review.json' % n))['parts']}
    h, s = r['horn'], r['spur']
    print('  %-9s %.3f        %.4f  %-6s             %-6s     %-6s | %.3f' % (n, h['seating']['seatedAreaFraction'], h['seating']['depth'], h['tip']['angleFromNormalDeg'], h['tip']['elevationDeg'], h['tip']['splayFromMidplaneDeg'], s['seating']['seatedAreaFraction']))
"

echo
echo "== Shape pilot: the reference tools on a locked camera =="
"$G" new --out ref.json --template quadruped > /dev/null
mkdir -p refs
for v in side front; do "$G" reference render ref.json --view $v --scale 400 --out refs --id $v > refs/$v.src.json; done
py "
import json, struct, zlib
def png_pixels(path):
    b = open(path, 'rb').read(); pos = 8; idat = b''; w = h = ct = 0
    while pos < len(b):
        n, t = struct.unpack('>I4s', b[pos:pos + 8]); d = b[pos + 8:pos + 8 + n]; pos += 12 + n
        if t == b'IHDR': w, h, bd, ct = struct.unpack('>IIBB', d[:10])
        if t == b'IDAT': idat += d
    raw = zlib.decompress(idat); ch = {6: 4, 2: 3}[ct]; stride = w * ch
    rows = []; prev = bytearray(stride); p = 0
    for _ in range(h):
        f = raw[p]; line = bytearray(raw[p + 1:p + 1 + stride]); p += 1 + stride
        for i in range(stride):
            a = line[i - ch] if i >= ch else 0; up = prev[i]; c = prev[i - ch] if i >= ch else 0
            if f == 1: line[i] = (line[i] + a) & 255
            elif f == 2: line[i] = (line[i] + up) & 255
            elif f == 3: line[i] = (line[i] + (a + up) // 2) & 255
            elif f == 4:
                pa, pb, pc = abs(up - c), abs(a - c), abs(a + up - 2 * c); pr = a if pa <= pb and pa <= pc else (up if pb <= pc else c)
                line[i] = (line[i] + pr) & 255
        rows.append(line); prev = line
    return w, h, ch, rows
srcs = []
for v, holdout in (('side', False), ('front', True)):
    s = json.load(open('refs/%s.src.json' % v)); s['approved'] = True; s['holdout'] = holdout
    w, h, ch, rows = png_pixels('refs/%s_regions.png' % v)
    c = s['regions']['labels']['eye_L']['color']; xs = ys = n = 0
    for y, line in enumerate(rows):
        for x in range(w):
            px = line[x * ch:(x + 1) * ch]
            if list(px[:3]) == c and (ch == 3 or px[3] > 0): xs += x; ys += y; n += 1
    s['landmarks'] = {'eye': {'at': [round(xs / n, 1), round(ys / n, 1)], 'model': {'region': 'eye_L'}}}
    srcs.append(s)
json.dump({'format': 'globberator.references', 'version': 1, 'brief': 'stock quadruped pilot', 'sources': srcs}, open('refs/manifest.json', 'w'))
"
"$G" reference lock refs/manifest.json --recipe ref.json --out refs.lock.json > /dev/null
py "
import json
r = json.load(open('ref.json'))
a = json.loads(json.dumps(r)); next(p for p in a['parts'] if p['uid'] == 'snout')['params']['radii'] = [0.065, 0.06, 0.16]; json.dump(a, open('snout_long.json', 'w'))
b = json.loads(json.dumps(r)); next(p for p in b['parts'] if p['uid'] == 'eye')['params']['offset'] = [0.07, 0.06, 0.19]; json.dump(b, open('eye_shift.json', 'w'))
"
echo '[{"op":"set","path":"parts.1.params.radii","value":[0.065,0.06,0.11]}]' > e_snout.json
echo '[{"op":"set","path":"parts.3.params.offset","value":[0.07,0.06,0.17]}]' > e_eye_half.json
echo '[{"op":"set","path":"parts.3.params.offset","value":[0.07,0.06,0.15]}]' > e_eye_fix.json
compare_at() { # OUT RECIPE [AGAINST]
  if [ $# -gt 2 ]; then "$G" reference compare "$2" --lock refs.lock.json --out "$1" --against "$3/comparison.json" > /dev/null
  else "$G" reference compare "$2" --lock refs.lock.json --out "$1" > /dev/null; fi
}
compare_at c_ref ref.json
compare_at c_snout snout_long.json
t0=$(now); "$G" apply snout_long.json e_snout.json --out snout_fixed.json > /dev/null; compare_at c_snout_fixed snout_fixed.json c_snout; echo "snout edit to locked comparison: $(since $t0) s"
compare_at c_eye eye_shift.json
t0=$(now); "$G" apply eye_shift.json e_eye_half.json --out eye_half.json > /dev/null; compare_at c_eye_half eye_half.json c_eye; echo "eye half edit to locked comparison: $(since $t0) s"
t0=$(now); "$G" apply eye_half.json e_eye_fix.json --out eye_fixed.json > /dev/null; compare_at c_eye_fixed eye_fixed.json c_eye_half; echo "eye final edit to locked comparison: $(since $t0) s"
py "
import json
print('lockId is the same in every comparison:', len({json.load(open(n + '/comparison.json'))['lockId'] for n in ('c_ref', 'c_snout', 'c_snout_fixed', 'c_eye', 'c_eye_half', 'c_eye_fixed')}) == 1)
def line(n):
    d = json.load(open(n + '/comparison.json'))
    iou = {s['id']: s['metrics']['iou'] for s in d['sources']}
    lm = {s['id']: s['metrics']['landmarks']['meanError'] for s in d['sources']}
    reg = {}
    for f in d['findings']:
        if f['code'] == 'reference.region': reg.setdefault(f['region'], {})[f['source']] = f['measure']['iou']
    own = sorted({(f['region'], f['owner']['instances'][0]) for f in d['findings'] if f['code'] == 'reference.region'})
    print('  %-14s whole-view IoU side %.4f front %.4f | eye landmark error side %s front %s | regions %s | owners %s' % (n, iou['side'], iou['front'], lm['side'], lm['front'], reg or 'none', own or 'none'))
for n in ('c_ref', 'c_snout', 'c_snout_fixed', 'c_eye', 'c_eye_half', 'c_eye_fixed'): line(n)
"
t0=$(now); "$G" reference propose eye_shift.json --lock refs.lock.json --out p_eye > p_eye.json; echo "propose on the eye shift: $(since $t0) s"
t0=$(now); "$G" reference propose snout_long.json --lock refs.lock.json --out p_snout > p_snout.json; echo "propose on the long snout: $(since $t0) s"
py "
import json
for n in ('p_snout', 'p_eye'):
    d = json.load(open(n + '.json'))
    print('  %-8s changes %s evaluations %s fitted %s held out %s' % (n, [(c['path'], c['from'], c['to']) for c in d['changes']], d['evaluations'], d['fittedViews'], d['heldOut']))
"
echo
echo "files for inspection (not committed): $W/m_base/section_*.png, $W/c_eye/overlay_side.png, $W/c_snout/overlay_side.png, $W/c_eye/sheet.png"
