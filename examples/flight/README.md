# Samara moth

A fictional seed-tailed moth with paired sails, tucked legs and a flexible stalk and spoon on each hindwing. The [original MIT design plate](reference.svg) defines dorsal and profile proportions. The [motion references](references.md) describe observed wing reversal and the limits of the real-animal analogues. The slower 14-frame, 30 fps display cycle is an artistic choice.

Use the [showcase prerequisites](../README.md). The recipe fits the local `wing.py` family. Animator revision 3 adds independent outer-sail flex and delayed spoon roll.

```bash
set -eo pipefail
export OPENBLAS_NUM_THREADS=1
S="$PWD/examples/flight"
D="$(mktemp -d)"
R="$D/runtime"
pf() { blender -b -t 2 --python-exit-code 1 -P "$R/pf.py" -- "$@"; }
mkdir -p "$R"
git archive 5e8d8df0c10c04b9d4f05fe074ad286146258b33 | tar -x -C "$R"
python3 "$S/prepare.py" "$R"
pf review "$S/recipe.json" --reference-view 0,89 --rear-join --out "$D/review"
```

Inspect the review PNGs for wing span, root placement and separation of the spoons. Set `NOTE` to your observations, then run

```bash
pf review "$S/recipe.json" --out "$D/review" --accept "$NOTE"
pf build "$S/recipe.json" --review "$D/review/review.json" --no-anim --formats blend --out "$D/fitted"
blender -b -t 2 "$D/fitted/samara_moth.blend" --python-exit-code 1 -P "$S/animate.py" -- "$R" "$D/export" 3
pf audit "$D/export/samara_moth.glb" --expect-clip wingbeat --expectations "$S/expectations.json" --frame-step .5 --out "$D/audit.json"
```

The editable rig and GLB are in `$D/export`. Play **wingbeat**. The half-frame audit measures surface witnesses on both wings and samples the loop boundary. Changes in contacts at the flexing wing roots and veins merit inspection. The audit omits general same-shell self-intersections. Full axial twirling in the animal analogue is outside this study.

Blender 4.3.2 clean-build GLB SHA-256: `a387787137b95b09ab80b6cb55bae083ea5fcddc55b754dc5afe4c0716e4b1f2`, matching the approved export.
