# Standing Beagle

Build the deep brisket, lifted stern, supported forelegs and drop ears of the standing Orienta Kennels dog. The walk and bounding run are in place. The sniff lowers the muzzle twice while the paws stay planted. The gallop is authored for this rig.

## 1. Inspect the inputs

Start with [the fitted recipe](recipe.json). It places the spine, mirrored leg chains, paws, tail and head. `fit.py` records the landmark-based fitting operations. `beagle_body.py`, `head.py` and `weights.py` define the sculpt and binding, including the medial elbow. The motion scripts bake the four actions and then fit and drive the ears. The source and the pinned framework are sufficient for the recipe workflow below.

The side photograph by BlueIllusions supplies projected proportions. Slyronit's and Mariano Szklanny's photos show different dogs at complementary angles. Hidden widths and joint centers are estimates. The [anatomy measurements](references/README.md), [ear sources](ear-references.md) and [walk and gallop observations](revision-references.md) credit the references. The external photos and films are optional visual references.

## 2. Review the standing fit

Use the [showcase prerequisites](../README.md). From the checkout root run

```bash
set -eo pipefail
export OPENBLAS_NUM_THREADS=1
S="$PWD/examples/land"
D="$(mktemp -d)"
R="$D/runtime"
pf() { blender -b -t 2 --python-exit-code 1 -P "$R/pf.py" -- "$@"; }
python3 "$S/runtime.py" "$R"
pf review "$S/recipe.json" --reference-view 90,0 --rear-join --out "$D/review"
```

Open the six PNGs in `$D/review`. Inspect the nape, brisket, forepaw contact line and both shoulders. The final flexible ears are fitted after this review. Set the shell variable `NOTE` to your observations. Repeat review after editing the recipe or local sculpt.

## 3. Build the fitted rig and bake motion

```bash
pf review "$S/recipe.json" --out "$D/review" --accept "$NOTE"
pf build "$S/recipe.json" --review "$D/review/review.json" --contacts --formats glb,blend --out "$D/fitted"
blender -b -t 3 --python-exit-code 1 -P "$S/motion/finalize.py" -- "$R" "$D/fitted/beagle.blend" "$D/four-track"
blender -b -t 3 --python-exit-code 1 -P "$S/motion/floppy_ears.py" -- "$R" "$D/four-track/beagle.blend" "$D/export"
```

`fitted/` holds the remeshed rig. `four-track/` holds the elbow-corrected scene, recipe, report and expectations consumed by the ear pass. Use `export/beagle.blend` to edit and `export/beagle.glb` for playback. The report records export checks and root travel. Read `export_checks.missing_clips`, `unexpected_clips` and each clip’s `playback` in `beagle.report.json`. For dense strain, contact and motion measurements, run `python3 "$S/motion/audit.py" "$R" "$D/export" "$D/dense-audit"`. The full reports can be large.

## 4. Inspect the exported joins

```bash
A="$D/export/beagle.glb"
blender -b -t 2 --python-exit-code 1 -P "$S/motion/fused_join.py" -- "$A" "$S/motion/fused_join_fixture.json" "$D/elbows.json" --expect pass
blender -b -t 2 --python-exit-code 1 -P "$S/motion/ear_checks.py" -- "$A" "$D/ears.json" --require-clear
```

The first check samples the medial elbow through each clip at eighth-frame intervals and in held bends. It compares triangle intersections and cross-section diameters to the fixture. The second measures ear attachment and free-blade contacts at half frames. Open the GLB and play idle, walk, run and sniff. Look at both elbows under load and the ear margins at peak head turn. The clean export passed both join checks. Across 656 half-frame poses, the dense audit still found 37 compressed and 20 stretched edges in walk, and 87 compressed and 159 stretched edges in run. Idle and sniff crossed neither strain limit. Inspect these regions under load and play the clips at normal speed.

## Reproduction boundary

The frozen-input release used Blender 4.3.2 to run the final ear pass on a previously saved four-track scene plus its recipe, report and expectations. That procedure reproduced GLB SHA-256 `4dd285cc6b87d75a1d17272cd92f844ee7ab6162bfd4e25785c9d16501fd0a54` byte for byte. Those binary inputs are outside this repository. The public commands regenerate that intermediate from the recipe, including a fresh Blender remesh. A clean clone with Blender 4.3.2, using only the tracked recipe, local sources and pinned Git object, regenerated the four-track input and produced the same release GLB digest. The reimport found exactly the four expected moving clips. Byte identity on a different Blender build or platform is unverified.
