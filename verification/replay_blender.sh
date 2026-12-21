#!/usr/bin/env bash
# Run from the clean source root. Argument is a fresh directory outside the checkout.
set -euo pipefail
test "$(git rev-parse HEAD)" = 4b24ba8f5b0d99713dc1bce89a445ac793a5e464
scripts=$(cd "$(dirname "$0")" && pwd)
d=$(realpath -m "$1")
case "$d/" in "$PWD/"*) echo "Use a new directory outside the checkout" >&2; exit 2;; esac
mkdir "$d"
cp "$scripts/pivot.py" "$scripts/check_glbs.py" "$d/"
# Keep the official test's temporary directory solely to inspect its saved outputs.
sed -e 's/with tempfile.TemporaryDirectory() as tmp:/if True:\n        tmp = str(Path(__file__).resolve().parent)/' \
    -e 's/legacy = Path(__file__).resolve().parents\[1\]/legacy = ROOT/' tests/fk_handoff.py >"$d/run.py"
PYTHONPATH="$PWD/tests" python3 "$d/run.py"
python3 pf.py glb verify "$d/handoff/edit" > "$d/verify.json"
blender -b "$d/baked.blend" --python-exit-code 1 -P "$d/pivot.py"
blender -b --python-exit-code 1 -P pf.py -- ship "$d/pivot.blend" --exact --out "$d/corrected"
python3 pf.py glb compare "$d/game/baked.glb" "$d/corrected/pivot.glb" --compressed-normals > "$d/pivot.json" || test -s "$d/pivot.json"
PYTHONPATH="$PWD" python3 "$d/check_glbs.py"
