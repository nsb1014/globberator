#!/usr/bin/env bash
# Phase 6 evidence for docs/construction-roadmap.md.
# Usage: rust/tools/phase6_evidence.sh GLOBBERATOR_BINARY WORK_DIR
#
# Runs the phase 6 tests with their scratch directories inside WORK_DIR, so
# every reference, lock, comparison and overlay they assert on stays there.
# Then it reads those exact files with the Python standard library and prints
# the measurements in docs/construction-evidence/phase-6.md. It also runs the
# command line once more on the fixture, from rendering the references to
# comparing an edited candidate. Exits non-zero on the first failure.
set -euo pipefail
G=$(realpath "$1"); W=$2
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
if [ -e "$W" ] && [ -n "$(ls -A "$W")" ]; then echo "choose a new or empty WORK_DIR: $W" >&2; exit 2; fi
mkdir -p "$W/t"; W=$(realpath "$W"); cd "$W"
echo "checkout: $(git -C "$ROOT" rev-parse --short HEAD)"

echo "== Reference comparison tests =="
log=tests.log
TMPDIR="$W/t" cargo test --manifest-path "$ROOT/rust/Cargo.toml" --locked --release -p gb-tools --test reference_v6 -- --test-threads 2 --nocapture > "$log" 2>&1 \
  || { grep -E "^test |panicked" "$log"; echo "tests failed; see $W/$log"; exit 1; }
grep -oE "^test [a-z0-9_]+ \.\.\. ok$" "$log" | sort
echo "tests: $(grep -cE '^test [a-z0-9_]+ \.\.\. ok$' "$log") passed"
echo
echo "-- Measured inside the tests --"
grep -oE "evidence: .*" "$log" | sed 's/^evidence: //' | sort

py() { python3 -I -c "$1"; }
one() { ls -d "$W"/t/$1 | head -1; }

echo
echo "== Each edit, per view: IoU, legacy profile change and the findings =="
EDITS=$(one "gb-v6-edits-*")
py "
import json
def load(n): return json.load(open('$EDITS/cmp_%s/comparison.json' % n))
base = load('base')
prof = {s['id']: s['legacyProfile']['model'] for s in base['sources']}
for n in ('base', 'eye', 'arm', 'gap', 'trunk'):
    c = load(n)
    print(n)
    for s in c['sources']:
        m = s['metrics']; lp = max(abs(a - b) for a, b in zip(s['legacyProfile']['model'], prof[s['id']]))
        print('  %-5s IoU %.4f contour p95 %.4f landmarks %d/%d mean %.4f legacy profile change %.4f' % (s['id'], m['iou'], m['contour']['p95'], m['landmarks']['usable'], m['landmarks']['total'], m['landmarks']['meanError'] or 0, lp))
    for f in c['findings']:
        if f['severity'] != 'info':
            print('    %-26s %-5s %-6s %s' % (f['code'], f.get('source', ''), f.get('region') or '', f['detail'][:110]))
print('static outputs of one comparison:', sorted(__import__('os').listdir('$EDITS/cmp_eye')))
"

echo
echo "== Calibration: the lock =="
CAM=$(one "gb-v6-camera-*")
py "
import json
l = json.load(open('$CAM/lock.json'))
for k, s in l['sources'].items():
    print('%-13s %-11s %s' % (k, s['status'], s.get('reason') or 'residual %s px of %s allowed, span %s px, %s, verified %s' % (s['residualPx'], s['allowedPx'], s['spanPx'], s['calibration'], s['verified'])))
"

echo
echo "== Command line, once more on the fixture =="
cp "$EDITS/base.json" fixture.json
cp "$EDITS/eye.json" eye.json
mkdir -p refs
for v in side front; do "$G" reference render fixture.json --view $v --scale 400 --out refs --id $v > refs/$v.source.json; done
python3 -I - "$W" <<'PY'
import json, sys, os
w = sys.argv[1]
src = [json.load(open(os.path.join(w, 'refs', v + '.source.json'))) for v in ('side', 'front')]
src[1]['holdout'] = True
for s in src: s['approved'] = True; s['checks'] = [{'name': s['id'] + ' silhouette', 'metric': 'iou', 'min': 0.94}]
json.dump({'format': 'globberator.references', 'version': 1, 'brief': 'the phase 6 fixture', 'sources': src}, open(os.path.join(w, 'refs', 'manifest.json'), 'w'), indent=1)
PY
"$G" reference lock refs/manifest.json --recipe fixture.json --out refs.lock.json > lock.out.json
"$G" reference compare eye.json --lock refs.lock.json --out cmp_eye > cmp_eye.out.json
py "
import json
c = json.load(open('cmp_eye.out.json'))
print('eye candidate: pass', c['pass'], '| findings', [(f['code'], f.get('region'), f['detail'][:70]) for f in c['findings'] if f['severity'] != 'info'])
print('files:', c['report'], c['sheet'])
"
echo "sheets: $W/cmp_eye/sheet.png and the overlays under $W/t/gb-v6-*/cmp_*/"
