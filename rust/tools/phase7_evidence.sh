#!/usr/bin/env bash
# Phase 7 evidence for docs/construction-roadmap.md.
# Usage: rust/tools/phase7_evidence.sh GLOBBERATOR_BINARY WORK_DIR
#
# Runs the phase 7 tests with their scratch directories inside WORK_DIR, so
# every recipe and serialized GLB they assert on stays there. Then it reads
# those exact files back: the plan's routes, the audit and deformation reports
# from the command line, the Three.js playback reports and the fin gap over
# the swimmer's cycle (from Three.js too). It ends with one timed motion edit,
# from recipe change to a baked preview, recorded as a baseline and not a gate.
# Needs node and the pinned Three.js (npm ci --prefix rust/tools). Exits
# non-zero on the first failure.
set -euo pipefail
G=$(realpath "$1"); W=$2
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
TOOLS=$ROOT/rust/tools
if [ -e "$W" ] && [ -n "$(ls -A "$W")" ]; then echo "choose a new or empty WORK_DIR: $W" >&2; exit 2; fi
[ -f "$TOOLS/node_modules/three/package.json" ] || { echo "run npm ci --prefix rust/tools first" >&2; exit 2; }
mkdir -p "$W/t"; W=$(realpath "$W"); cd "$W"
echo "checkout: $(git -C "$ROOT" rev-parse --short HEAD)"
echo "node $(node --version), three $(python3 -I -c "import json; print(json.load(open('$TOOLS/node_modules/three/package.json'))['version'])")"

echo "== Motion tests =="
log=tests.log
TMPDIR="$W/t" GB_THREE_DIR="$TOOLS" cargo test --manifest-path "$ROOT/rust/Cargo.toml" --locked --release -p gb-tools \
  --test motion_v7 --test legacy_controls -- --test-threads 2 --show-output > "$log" 2>&1 \
  || { grep -E "^test |panicked" "$log"; echo "tests failed; see $W/$log"; exit 1; }
grep -oE "^test [a-z0-9_]+ \.\.\. ok$" "$log" | sort
echo "tests: $(grep -cE '^test [a-z0-9_]+ \.\.\. ok$' "$log") passed"
grep -q "skipped: run npm ci" "$log" && { echo "the Three.js playback test was skipped"; exit 1; }

py() { python3 -I -c "$1"; }
one() { ls -d "$W"/t/$1 | head -1; }

echo
echo "== Routes: plan, discovery and bake on the same decision =="
ROUTE=$(one "gb-v7-route-*")
"$G" motion plan "$ROUTE/hexapod.json" > plan.json
"$G" motion plan "$ROOT/rust/crates/gb-tools/tests/fixtures/legacy/six_leg.recipe.json" > six.json
"$G" motion plan "$ROOT/rust/crates/gb-tools/tests/fixtures/legacy/quadruped.recipe.json" > quad.json
py "
import json
p = json.load(open('plan.json'))
cap = p['capability']
print('pairs (tail to head):', cap['pairs'])
print('alternating groups:  ', cap['supportGroups']['alternating'])
rep = {c['name']: c for c in json.load(open('$(ls "$ROUTE"/b/*.report.json)'))['clips']}
for c in p['clips']:
    g = c.get('gait') or {}
    d = rep.get(c['name'], {}).get('dispatch', {})
    s = c.get('schedule') or {}
    print('  %-12s %-9s %-16s baked %-16s duty %-5s %6s Hz stride %-5s speed %-6s feasible %-5s min support %s' % (c['name'], c['engine'], c['reason'], d.get('reason'),
        g.get('duty'), round(g['frequencyHz'], 3) if g.get('frequencyHz') else None, g.get('stride'), round(s['speed'], 3) if s.get('speed') else None, s.get('feasible'), s.get('minimumSupportCount')))
for name, f in (('six_leg (phase 1 capture)', 'six.json'), ('quadruped (legacy control)', 'quad.json')):
    print(name)
    for c in json.load(open(f))['clips']:
        codes = [d['code'] + (str(d.get('limbs')) if d.get('limbs') else '') for d in c.get('diagnostics', []) if d['code'].startswith('motion.')]
        print('  %-8s %-10s %-18s %s' % (c['name'], c['engine'], c['reason'], ' '.join(codes)))
"

echo
echo "== Staggered six-leg trot: footdown phase per foot =="
SIX=$(one "gb-v7-six-*")
py "
import json, struct
b = open('$(ls "$SIX"/b/*.glb)', 'rb').read()
n = struct.unpack_from('<I', b, 12)[0]
meta = json.loads(b[20:20 + n])
for a in meta['animations']:
    if a['name'] not in ('walk', 'trot'): continue
    ev = {e['foot']: round(e['phase'], 3) for e in a['extras']['globberator']['events'] if e['type'] == 'footdown'}
    print('  %-5s' % a['name'], ' '.join('%s %s' % (k, ev[k]) for k in sorted(ev, key=lambda k: (ev[k], k))))
"

echo
echo "== Two measured strides on one rig (requested 0.30 and 0.55 at 1.2 Hz) =="
STR=$(one "gb-v7-strides-*")
for m in rm ip; do "$G" motion audit "$(ls "$STR"/$m/*.glb)" --recipe "$STR/hexapod.json" --out "strides_$m.json" > /dev/null; done
py "
import json
for m, label in (('rm', 'root motion'), ('ip', 'in place')):
    a = json.load(open('strides_%s.json' % m))
    print('%s: clean %s, %d findings' % (label, a['clean'], len(a['findings'])))
    for c in a['clips']:
        if c['clip'].startswith('stride'):
            s = c['stride']
            print('  %-12s %.4f recipe units per cycle (%.4f m), %.3f Hz, from %s' % (c['clip'], s['measuredRecipeUnits'], s['measured'], c['frequencyHz'], s['source']))
"

echo
echo "== Curved swimmer: axial wave and folding fin tips =="
SWIM=$(one "gb-v7-swim-*")
"$G" motion audit "$SWIM/b/swimmer.glb" --recipe "$SWIM/swimmer.json" --out swim_audit.json > /dev/null
"$G" motion plan "$SWIM/swimmer.json" > swim_plan.json
py "
import json
c = [c for c in json.load(open('swim_plan.json'))['clips'] if c['name'] == 'cruise'][0]
print('cruise: %s, ops in %s, order %s, conflicts %d' % (c['reason'], c['ops']['units']['time'], c['ops']['order'], len(c['ops']['conflicts'])))
a = json.load(open('swim_audit.json')); print('audit clean:', a['clean'])
"
cat > fins.mjs <<'EOF'
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { join } from 'node:path';
const [dir, glb] = process.argv.slice(2);
const T = await import(pathToFileURL(join(dir, 'node_modules/three/build/three.module.js')).href);
const { GLTFLoader } = await import(pathToFileURL(join(dir, 'node_modules/three/examples/jsm/loaders/GLTFLoader.js')).href);
const b = readFileSync(glb);
const l = new GLTFLoader(); l.register((p) => { p.loadTexture = () => Promise.resolve(null); return { name: 'notex' }; });
const g = await new Promise((r, e) => l.parse(b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength), '', r, e));
const clip = g.animations.find((a) => a.name === 'cruise');
const m = new T.AnimationMixer(g.scene); const act = m.clipAction(clip); act.setLoop(T.LoopOnce); act.clampWhenFinished = true;
const p = (n) => { const v = new T.Vector3(); g.scene.getObjectByName(n).getWorldPosition(v); return v; };
for (const side of ['L', 'R']) {
  const gaps = [];
  for (let i = 0; i <= 16; i++) { act.reset().play(); m.setTime(clip.duration * i / 16); g.scene.updateMatrixWorld(true); gaps.push(p(`fin_a_tip_${side}`).distanceTo(p(`fin_b_tip_${side}`))); }
  console.log(`  ${side} fin tip gap over the cycle (m, 17 samples): ` + gaps.map((x) => x.toFixed(3)).join(' '));
}
EOF
node fins.mjs "$TOOLS" "$SWIM/b/swimmer.glb"

echo
echo "== Seeded faults: findings with chain and time =="
F=$(one "gb-v7-faults-*")
"$G" motion audit "$(ls "$F"/rm/*.glb)" --recipe "$F/faults.json" --out faults_rm.json > /dev/null
"$G" motion audit "$(ls "$F"/ip/*.glb)" --recipe "$F/faults.json" --out faults_ip.json > /dev/null
"$G" motion audit "$(ls "$F"/h/*.glb)" --recipe "$F/clash.json" --out faults_clash.json > /dev/null
"$G" motion audit "$(ls "$F"/x/*.glb)" --recipe "$F/cross.json" --out faults_cross.json > /dev/null
"$G" motion audit "$(ls "$F"/x30/*.glb)" --recipe "$F/cross.json" --out faults_cross30.json > /dev/null
( "$G" build "$F/clash.json" --out clash_build 2>&1 || true ) | grep -oE "motion.conflict[^\"]*" | head -1 | sed 's/^/build refuses: /'
py "
import json
for f, label in (('faults_rm.json', 'root motion'), ('faults_ip.json', 'in place'), ('faults_clash.json', 'clash recipe'), ('faults_cross.json', 'kick, 4 keys/s'), ('faults_cross30.json', 'kick, 30 keys/s (control)')):
    a = json.load(open(f))
    print('%s: %d findings' % (label, len(a['findings'])))
    for x in a['findings']:
        extra = {k: x[k] for k in ('drift', 'ratioToRootTravel', 'directionCos', 'pelvis', 'againstRoot', 'hypothesis', 'peakBendDeg', 'depth', 'clearAtKeys', 'keys', 'worstKey', 'joint', 'ops', 'supports') if k in x}
        print('  %-12s %-18s chain %-8s interval %s %s' % (x['clip'], x['kind'], x.get('chain'), x.get('interval'), json.dumps(extra)))
    clean = [c['clip'] for c in a['clips'] if not any(x['clip'] == c['clip'] for x in a['findings'])]
    print('  clean clips:', clean)
"

echo
echo "== Secondary motion: bounded, locked, residual when the budget runs out =="
SEC=$(one "gb-v7-secondary-*")
py "
import json
r = json.load(open('$(ls "$SEC"/b/*.report.json)'))
for c in r['clips']:
    for t in c.get('secondary') or []:
        owners = sorted({b['owner'] for b in t.get('blocked', [])})
        print('  %-12s %-5s blend %-6s peak %5.2f deg limit %-14s blocked %d %s' % (c['name'], t['chain'], t['blend'], t['peakDeg'], t.get('limit'), len(t.get('blocked', [])), owners))
    w = c.get('wholeBodyCorrection') or {}
    print('  %-12s correction passes %s of %s, exhausted %s, residual %s' % (c['name'], w.get('passes'), w.get('passBudget'), w.get('budgetExhausted'), w.get('residual')))
"

echo
echo "== Weight repair rechecked on every LOD (knee p99 area stretch) =="
WT=$(one "gb-v7-weights-*")
B=middle_lower_L,middle_lower_R
"$G" motion deform "$(ls "$WT"/c/*.glb)" --clips walk,trot --bones $B --out deform_clean.json > /dev/null
"$G" motion deform "$(ls "$WT"/s/*.glb)" --clips walk,trot --bones $B --out deform_seeded.json > /dev/null
"$G" motion deform "$(ls "$WT"/r/*.glb)" --clips walk,trot --bones $B --against "$(ls "$WT"/s/*.glb)" --out deform_repaired.json > /dev/null
py "
import json
c, s, r = (json.load(open('deform_%s.json' % n)) for n in ('clean', 'seeded', 'repaired'))
k = lambda l: '/'.join('%.2f' % l['bones'][b]['p99Stretch'] for b in ('middle_lower_L', 'middle_lower_R'))
for i, l in enumerate(r['lods']):
    w = l['weightChange']
    print('  %s %5d tris  clean %s  seeded %s  repaired %s  changed %d of %d matched vertices, bones %s' % (l['name'], l['triangles'], k(c['lods'][i]), k(s['lods'][i]), k(l), w['changedVertices'], w['matchedVertices'], {b: v for b, v in w['bones'].items()}))
print('corrections:', {k: v['supported'] for k, v in r['corrections'].items()})
"

echo
echo "== Targeted diagnosis of one seeded fault, one reversible edit and its undo =="
DG=$(one "gb-v7-diagnose-*")
echo "flags: motion deform GLB --diagnose DIR --recipe seeded.json --clips walk,trot --bones middle_lower_L,middle_lower_R"
echo "(the agent narrows to the two knees it suspects; the tool then picks the clip, key, interval and region inside that filter)"
"$G" motion deform "$(ls "$DG"/base/*.glb)" --diagnose unfiltered --recipe "$DG/seeded.json" > /dev/null
py "
import json
u = json.load(open('unfiltered/diagnosis.json'))
print('unfiltered, same GLB, no --clips or --bones: clip %s, bone %s, chain %s, worst %.4f s (not the seeded knee; the ranking is unchanged)' % (u['clip'], u['bone'], u['chain'], u['worstTime']))
"
py "
import json
d, e, u = (json.load(open('$DG/%s/diagnosis.json' % k)) for k in ('d-base', 'd-edit', 'd-undo'))
print('fault: clip %s, %s, bone %s, chain %s, worst %.4f s, interval %.4f-%.4f s, region %d triangles at %s (radius %.4f m)' % (d['clip'], d['lodName'], d['bone'], d['chain'], d['worstTime'], d['interval']['from'], d['interval']['to'], d['region']['triangles'], d['region']['restCenter'], d['region']['restRadius']))
print('weight mix in the region:', d['region']['weights'])
for k, v in d['indicators'].items():
    print('  %-8s %s' % (k, {x: y for x, y in v.items() if x != 'chainFindings'}))
print('likely:', d['likely'], ' control:', d['control']['path'], json.dumps(d['control'].get('edit')))
print('crops:', [c.split('/')[-1] for c in d['crops']])
for name, r in (('edit', e), ('undo', u)):
    c = r['comparison']
    print('%-4s region p95 stretch prev/worst/next: before %s after %s change %s, max key shift %s s' % (name, c['before'], c['after'], c['change'], c['maxTimeShift']))
"
cmp "$(ls "$DG"/undo/*.glb)" "$(ls "$DG"/base/*.glb)" && echo "undo build is byte-identical to the seeded build"

echo
echo "== Six-leg body transfer: views and one timeline =="
BD=$(one "gb-v7-body-*")
py "
import json
b = json.load(open('$BD/inspect/playback.json'))['playback'][0]['bodyTransfer']
print('image %s; support %s..%s feet; path ranges (m): %s' % (b['image'].split('/')[-1], b['supportCount']['min'], b['supportCount']['max'], json.dumps(b['rangeMetres'])))
"

echo
echo "== Three.js playback of the serialized GLBs against the engine sampler =="
TH=$(one "gb-v7-three-*")
py "
import json
for m, label in (('ip', 'in place'), ('rm', 'root motion')):
    r = json.load(open('$TH/%s.three.json' % m))
    print('%s: three r%s, pass %s, tolerance %s m' % (label, r['three'], r['pass'], r['tolerance']))
    for c in r['clips']:
        kinds = ' '.join('%s %d/%.1e' % (k, v['samples'], v['maxError']) for k, v in sorted(c['byKind'].items()))
        seam = ' '.join('%.1e' % x for x in c.get('loopSeam') or [])
        rep = ' '.join('%s@%.3fs %.1e' % (x['side'].split()[0], x['playedTime'], x['maxError']) for x in c['repeat']['samples'])
        print('  %-12s max %.2e m  %s' % (c['name'], c['maxError'], kinds))
        print('  %-12s cycle delta %.4f m (%s); seam per LOD %s; seam travel %.4f m; repeat %s' % ('', c['cycleDelta']['length'], c['cycleDelta']['source'], seam, c['seamTravel'][0], rep))
for m, label in (('ip', 'broken in place (one bone key turned 30 deg)'), ('rm', 'broken root motion (pelvis carries the travel too)')):
    r = json.load(open('$TH/%s-broken.three.json' % m))
    print('%s: pass %s' % (label, r['pass']))
    for c in r['clips']:
        print('  %-12s pass %s %s seam travel %.4f m, cycle delta %.4f m' % (c['name'], c['pass'], c.get('error') or '', c['seamTravel'][0], c['cycleDelta']['length']))
"

echo
echo "== Gait schedule: exact support gaps and the solver's duty range =="
for d in 0.4999 0.5 0.97; do
  py "
import json
v = json.load(open('$ROOT/rust/crates/gb-tools/tests/fixtures/phase7/hexapod.recipe.json'))
v['motion']['clips']['g'] = {'gait': {'groups': 'alternating', 'duty': $d, 'frequencyHz': 1.2}}
v['motion']['include'] = ['idle', 'g']
json.dump(v, open('duty.json', 'w'))
"
  out=$("$G" motion plan duty.json 2>&1 || true)
  echo "duty $d: $(echo "$out" | python3 -I -c "
import json, sys
t = json.loads(sys.stdin.read())
if 'error' in t:
    print('refused:', t['error'])
else:
    c = [c for c in t['clips'] if c['name'] == 'g'][0]
    print(c.get('error') or 'accepted, aerial intervals %s' % c['gait']['aerialIntervals'])
")"
done

echo
echo "== Legacy gallop on the six-leg recipe, pinned against the bf874d9 engine =="
grep -E "six_leg_gallop_keeps_the_legacy_fallback" "$log"

echo
echo "== Typed contacts checked against the baked pose =="
TC=$(one "gb-v7-contacts-*")
py "
import json
import glob
rep = json.load(open(glob.glob('$TC/keep/*.report.json')[0]))
c = [c for c in rep['clips'] if c['name'] == 'g'][0]
print('keep (plant fore_L 0.1-0.5 + tail sway): stance %s' % c['stance'])
for t in c['typedContacts']:
    print('  ', json.dumps(t))
"
for case in swing lift; do
  ( "$G" build "$TC/$case.json" --out "contacts_$case" 2>&1 || true ) | grep -oE "motion.typedContact[^\"]*" | head -1 | sed "s/^/$case refused: /"
done

echo
echo "== Turned trunk (45 deg) planned in its heading =="
TU=$(one "gb-v7-turned-[0-9]*")
"$G" motion plan "$TU/turned.json" > turned_plan.json
py "
import json
p = json.load(open('turned_plan.json'))
for ch in p['capability']['chains']:
    if ch['key'] in ('fore_L', 'fore_R'):
        print('%s mountLateral %s' % (ch['key'], [round(x, 4) for x in ch['mountLateral']]))
c = [c for c in p['clips'] if c['name'] == 'walk_fwd_left'][0]
print('walk_fwd_left diagnostics:', [(d['code'], d['severity'], d.get('yawDeg')) for d in c.get('diagnostics', [])])
"
grep -E "^pair asymmetry \(straight, 45, 90\)" "$log" || true
grep -E "^heading bake against the straight clip" "$log" || true
echo "per phase, the turned trunk against the straight one (heading plus mesh):"
grep -E "^per-phase difference from straight" "$log" || true
TR=$(one "gb-v7-turned-travel-[0-9]*")
for mode in ip rm; do
  "$G" motion audit "$TR/$mode/hexapod.glb" --recipe "$TR/turned.json" > "turned_audit_$mode.json"
done
py "
import json, math
for mode, name in (('ip', 'in place'), ('rm', 'root motion')):
    r = json.load(open('turned_audit_%s.json' % mode))
    c = [c for c in r['clips'] if c['clip'] == 'trot'][0]
    print('%s: findings %s, speed %s, declared %s, rootTravel %s' % (name, [f['kind'] for f in r['findings'] if f['clip'] == 'trot'], c['speed']['measured'], c['speed']['declared'], c['rootTravel']))
    print('   worst support drift %.5f m (slip tolerance %.5f)' % (max(s.get('maxDrift', 0) for s in c['supports'].values()), r['tolerance']['slip']))
"
echo "the world-frame control keeps its warning:"
"$G" motion plan "$(one "gb-v7-turned-world-[0-9]*")/world.json" | py "
import json, sys
p = json.load(sys.stdin)
c = [c for c in p['clips'] if c['name'] == 'trot'][0]
print([(d['severity'], d['next'][:90]) for d in c['diagnostics'] if d['code'] == 'motion.trunkHeading'])
"

echo
echo "== Authored support: a hip, knee and foot with a heel-to-toe patch =="
PA=$(one "gb-v7-patch-[0-9]*")
"$G" motion plan "$PA/patch.json" > patch_plan.json
PD=$(one "gb-v7-patch-deferred-[0-9]*")
"$G" motion audit "$PD/b/hexapod.glb" --recipe "$PD/patch.json" > patch_audit.json
py "
import json
a = json.load(open('patch_plan.json'))['capability']
print('authored contacts:', json.dumps(a['authoredContacts']))
print('supports:', a['supports'])
r = json.load(open('patch_audit.json'))
c = [c for c in r['clips'] if c['clip'] == 'g'][0]
print('audit clean:', r['clean'], 'findings:', len(r['findings']), 'slip tolerance %.5f m' % r['tolerance']['slip'])
for k in ('prop_foot_L', 'prop_foot_R', 'fore_L', 'hind_R'):
    s = c['supports'][k]
    print('  %-12s markers %d maxDrift %.5f' % (k, len(s['markers']), s['maxDrift']))
"
echo "the patch has width, and every marker plants in the serialized stance:"
grep -E "^prop_foot_[LR]: patch" "$log" || true
PW=$(one "gb-v7-patch-width-[0-9]*")
"$G" motion audit "$PW/b/hexapod.glb" --recipe "$PW/width.json" | py "
import json, sys
r = json.load(sys.stdin)
c = [c for c in r['clips'] if c['clip'] == 'g'][0]
for k in ('prop_foot_L', 'prop_foot_R'):
    print('  %s markers %s' % (k, [m.split('_')[-1] for m in c['supports'][k]['markers']]))
    print('  %s markerDrift %s (slip tolerance %.5f)' % (k, c['supports'][k]['markerDrift'], r['tolerance']['slip']))
"
PT=$(one "gb-v7-patch-turned-[0-9]*")
"$G" motion audit "$PT/b/hexapod.glb" --recipe "$PT/turned-patch.json" | py "
import json, sys
r = json.load(sys.stdin)
c = [c for c in r['clips'] if c['clip'] == 'g'][0]
print('on the 45 deg trunk: findings', len(r['findings']), ' prop drift', c['supports']['prop_foot_L']['maxDrift'], c['supports']['prop_foot_R']['maxDrift'])
"

echo
echo "== Baseline (not a gate): one motion edit to a baked preview =="
cp "$ROUTE/hexapod.json" edit.json
py "
import json
v = json.load(open('edit.json')); v['motion']['clips']['stride_long']['gait']['stride'] = 0.45; json.dump(v, open('edit.json', 'w'))
"
t0=$(date +%s.%N)
"$G" build edit.json --out edit --clips stride_long --lods 6000 --texture 128 > /dev/null
t1=$(date +%s.%N)
"$G" inspect edit.json --glb "$(ls edit/*.glb)" --clips stride_long --out edit_inspect > /dev/null
t2=$(date +%s.%N)
"$G" motion audit "$(ls edit/*.glb)" --recipe edit.json --out edit_audit.json > /dev/null
t3=$(date +%s.%N)
py "
import json
a = json.load(open('edit_audit.json'))
s = [c for c in a['clips'] if c['clip'] == 'stride_long'][0]['stride']
print('stride_long 0.55 -> 0.45: build %.2f s, preview %.2f s, audit %.2f s; measured %.4f recipe units per cycle, clean %s' % ($t1 - $t0, $t2 - $t1, $t3 - $t2, s['measuredRecipeUnits'], a['clean']))
"
echo
echo "evidence complete"
