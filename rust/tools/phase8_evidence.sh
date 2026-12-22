#!/usr/bin/env bash
# Phase 8 evidence for docs/construction-roadmap.md.
# Usage: rust/tools/phase8_evidence.sh GLOBBERATOR_BINARY WORK_DIR
#
# Runs the phase 8 tests with their scratch directories inside WORK_DIR, then
# reads the harness back through the command line: the frozen series, the
# runner flow on the stock quadruped (a probe, not a baseline), the support
# protocol and the action gates on controls with known answers, and the two dev-only pilots with each edit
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
  --test benchmark_v8 --test benchmark_preflight_v8 --test benchmark_rules --test mount_review_v8 --test shape_pilot_v8 -- --test-threads 2 --show-output > "$log" 2>&1 \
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
echo "== The runner's launch path on the legacy quadruped fixture against the cat brief (a probe, not a baseline) =="
cp "$ROOT/rust/crates/gb-tools/tests/fixtures/legacy/quadruped.recipe.json" quad.json
"$G" build quad.json --out quad_build --lods 6000,3000,1200 --texture 128 > quad_build.json
"$G" benchmark prepare --repo "$ROOT" --out packs --runner runner --revision "$(git -C "$ROOT" rev-parse HEAD)" --brief cat --engine "$G" > handoff.json
"$G" benchmark start --repo "$ROOT" --runner runner --pack packs/cat --kind first --model gpt-6.3-astra --effort medium --hardware evidence > start.json
cp "$(py "import json; print(json.load(open('quad_build.json'))['glb'])")" packs/cat/delivery/creature.glb
cp quad.json packs/cat/delivery/recipe.json
# The agent's own file is a self-report only: what it writes there decides no runner field.
echo '{"assisted_with": [], "blocked_requirements": [], "outcome": "completed", "agent": {"model": "forged", "effort": "high"}}' > packs/cat/run.json
"$G" benchmark finish --runner runner --record cat-first-1 --outcome completed --exit-code 0 > finish.json
"$G" benchmark score runner/runs/cat-first-1 --repo "$ROOT" --no-render > score.json
"$G" benchmark ledger runner --repo "$ROOT" > ledger.json
py "
import json, os
h = json.load(open('handoff.json')); st = json.load(open('start.json'))['start']; fi = json.load(open('finish.json'))['finish']
print('series', h['series'], '| agent', h['agent']['model'], h['agent']['effort'], '| engine digest', h['engineDigest'][:16], '| library lock', h['libraryLock'][:16])
ctx = sorted(os.path.relpath(os.path.join(d, f), 'packs/cat/workspace') for d, _, fs in os.walk('packs/cat/workspace') for f in fs)
print('context files:', len(ctx))
for banned in ('rust/examples', 'docs/benchmarks', 'docs/construction-evidence', 'docs/construction-roadmap.md', 'work', '.globberator'):
    assert not any(c == banned or c.startswith(banned + '/') for c in ctx), banned
print('excluded paths absent: rust/examples, docs/benchmarks, docs/construction-evidence, the roadmap, work, .globberator')
print('launch:', h['runs'][0]['launch']['workingDirectory'].split('/')[-2:], h['runs'][0]['launch']['engine'], h['runs'][0]['launch']['read'])
print('start.json (runner side): agent %s/%s matches series %s, hardware %s' % (st['agent']['model'], st['agent']['effort'], st['agent']['matches_series'], st['hardware']))
print('finish.json: outcome %s after %s min, engine binary changed %s' % (fi['outcome'], fi['elapsed_minutes'], fi['engine_binary_changed']))
s = json.load(open('score.json')); a = s['automatic']
print('scorer reads the runner record, not run.json: agent', s['runner']['agent'])
print('status', s['status'], '| automatic pass', a['pass'], '| reviewer record', s['review']['state'])
for m in a['measurements']:
    print('  %-18s %-5s value %s range %s tolerance %s' % (m['id'], m['pass'], m['value'], m['range'], m['tolerance']))
print('  actions:', {x['action']: ('passes' if x['pass'] else ('missing' if not x['present'] else 'blocked')) for x in a['actions']})
r = s['recorded']
print('  declared body length %s m, measured %s m (ratio %s)' % (r['scale']['declaredBodyLengthM'], r['scale']['measuredLengthM'], r['scale']['ratio']))
l = json.load(open('ledger.json'))['summary']['first']
print('  ledger, first runs: started %s, fail %s, pass %s' % (l['started'], l['fail'], l['pass']))
"

echo
echo "== Controls for the support protocol and the action gates (built from the six-leg fixture) =="
mkdir -p controls/repo/docs/benchmarks
cp "$ROOT"/docs/benchmarks/*.json controls/repo/docs/benchmarks/
py "
import json, copy
base = json.load(open('$ROOT/rust/crates/gb-tools/tests/fixtures/phase7/hexapod.recipe.json'))
tripod = lambda ov: {'gait': {'groups': 'tripod', 'duty': 0.6, 'frequencyHz': 1.2, 'stride': 0.3}, 'overlay': ov}
def put(name, r): json.dump(r, open('controls/%s.json' % name, 'w'))
put('hexapod', base)
d = copy.deepcopy(base); t = copy.deepcopy([l for l in d['limbs'] if l['uid'] == 'middle'][0]); t['uid'] = 'middle2'; d['limbs'].append(t); put('duplicate', d)
f = copy.deepcopy(base); f['limbs'] = [l for l in f['limbs'] if l['uid'] != 'middle']; put('four', f)
g = copy.deepcopy(base); g['motion']['include'] = ['idle', 'dangle']
g['motion']['clips']['dangle'] = tripod({'bone:middle_paw_L.translation': [[0.0, 0, 0.12, 0], [1.0, 0, 0.12, 0]]}); put('dangle', g)
q = copy.deepcopy(base); q['motion']['include'] = ['idle', 'stride_short', 'slip', 'sunk']
q['motion']['clips']['slip'] = tripod({'bone:fore_paw_L.translation': [[0.0, 0, 0, 0], [0.5, 0, 0, 0.08], [1.0, 0, 0, 0]]})
q['motion']['clips']['sunk'] = tripod({'bone:pelvis.translation': [[0.0, 0, -0.1, 0], [1.0, 0, -0.1, 0]]}); put('seeded', q)
b = json.load(open('controls/repo/docs/benchmarks/briefs.json'))
for bid, acts, rng in (('p6', ['idle', 'stride_short'], [6, 6]), ('p4', ['idle', 'stride_short'], [4, 4]), ('pd', ['idle', 'dangle'], [6, 6]), ('ps', ['idle', 'stride_short', 'slip', 'sunk'], [6, 6])):
    b['briefs'].append({'id': bid, 'challenge': 'control', 'brief': 'control', 'references': {'text_only': True, 'images': []}, 'cameras': ['side'], 'scale': {'body_length_m': 0.9},
        'required_features': ['a tail'], 'actions': acts, 'acceptance': [{'id': 'ground_contacts', 'measure': 'm', 'range': rng, 'tolerance': 0}]})
json.dump(b, open('controls/repo/docs/benchmarks/briefs.json', 'w'))
"
n=0
ctl() { # NAME RECIPE BRIEF
  n=$((n + 1)); d=controls/run_$1; mkdir -p "$d/delivery"
  "$G" build "controls/$2.json" --out "controls/b_$1" --lods 6000,3000,1200 --texture 128 > "controls/b_$1.json"
  cp "$(py "import json; print(json.load(open('controls/b_$1.json'))['glb'])")" "$d/delivery/creature.glb"
  py "
import json, hashlib
sha = hashlib.sha256(open('$d/delivery/creature.glb', 'rb').read()).hexdigest()
json.dump({'brief': '$3', 'kind': 'first', 'series': 'probe', 'started_at': '2027-01-01T00:00:00Z', 'agent': {'model': 'gpt-6.3-astra', 'effort': 'medium', 'matches_series': True},
  'engine': {'revision': 'probe', 'binary_sha256': None}, 'library_lock': 'probe', 'limits': {'wall_clock_minutes': 120}}, open('$d/start.json', 'w'))
json.dump({'finished_at': '2027-01-01T00:10:00Z', 'elapsed_minutes': 10.0, 'claimed_outcome': 'completed', 'outcome': 'completed', 'engine_binary_changed': False, 'delivery': {'glb_sha256': sha}}, open('$d/finish.json', 'w'))
json.dump({'assisted_with': [], 'blocked_requirements': []}, open('$d/self_report.json', 'w'))
"
  "$G" benchmark score "$d" --repo controls/repo --no-render > "$d/score.json"
}
ctl hexapod hexapod p6; ctl duplicate duplicate p6; ctl four four p6; ctl dangle dangle pd; ctl hexapod4 hexapod p4; ctl four4 four p4; ctl seeded seeded ps
py "
import json
print('support protocol: distinct intended support regions over 32 samples of one cycle (concurrent count reported apart)')
print('  control                brief range  count  pass  concurrent min/max  first-frame (diagnostic)')
for name, rng in (('hexapod', '6'), ('duplicate', '6'), ('four', '6'), ('dangle', '6'), ('hexapod4', '4'), ('four4', '4')):
    s = json.load(open('controls/run_%s/score.json' % name)); m = [x for x in s['automatic']['measurements'] if x['id'] == 'ground_contacts'][0]; d = m['detail']
    print('  %-22s %-12s %-6s %-5s %s/%s                 %s' % (name, rng, m['value'], m['pass'], d['concurrent']['min'], d['concurrent']['max'], d['diagnostic']['firstFrame']))
s = json.load(open('controls/run_seeded/score.json'))
print('action gates on one export (existing structural and grounded-action gates, applied to the GLB):')
for a in s['automatic']['actions']:
    print('  %-13s plays %-5s pass %-5s %s' % (a['action'], a['playback']['plays'], a['pass'], [f['gate'] for f in a['blockingFailures']]))
print('  status', s['status'])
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
cp "$ROOT/rust/crates/gb-tools/tests/fixtures/legacy/quadruped.recipe.json" ref.json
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
