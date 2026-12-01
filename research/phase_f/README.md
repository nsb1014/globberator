# Phase F motion review

## Matched biped runs

The three fixtures use the same neutral trunk, legs, feet and run speed. Each row of a sheet shows the same stride from one camera. The remounted arms sit lower, have a rotated mount and use a 22–36° elbow range.

| Run | Side and oblique views | Arm behavior |
| --- | --- | --- |
| Armless | [Stride sheet](armless.webp) | The legs and torso complete the run. |
| Conventional | [Stride sheet](conventional.webp) | The elbow flexes through 56–88°. Both hands swing ahead of and behind their shoulders, opposite the same-side ankles. [Before and after](conventional_comparison.webp) |
| Remounted | [Stride sheet](remounted.webp) | The fitted elbow uses about 25–36° of its 22–36° range. It travels to both sides of the shoulder line as the hands counter-swing. [Before and after](remounted_comparison.webp) |

We sampled a steady stride at 48 phases per rig. The three runs produced identical pelvis, torso-roll, ankle and travel traces. Both feet were in swing for 11 samples, with six consecutive samples of measured ground clearance. The pelvis rose by 3.92% of leg length on average in flight relative to stance. The torso rolled through 3.02°.

The former run centered the ankle under the hip and left the loaded sole forward of the body. With the fitted sole centered, the two feet pass within 3% of leg length of the torso’s vertical centerline at midstance. The knees travel aft of the torso on push-off and forward in recovery.

A foot rolls from heel to sole to toe, so the loaded skin vertex changes during stance. The worst drift of a single loaded vertex was 0.64% of leg length. Registering successive contact points to the same footprint gave 0.81% across the entire stance, within the 2.5% limit. In both armed rigs, the exposed arm mesh cleared the torso and same-side leg at every sample. The collision check excludes the upper-arm portion seated in the neutral shoulder. [Per-rig measurements](bipeds.json)

## Weight-bearing hands

The four-support walk uses folded hands in front and plantigrade feet behind. The check tracks a skin vertex on the back of each supporting middle phalanx on the index, middle and ring fingers of both hands. Over two cycles, each hand lifted twice and landed twice as the trunk advanced 0.637 average support-limb lengths. The largest displacement of a planted vertex was below 0.0001% of forelimb length. Maximum height error was 0.27%, and each hand cleared 17% during swing. The thumb, little finger and tucked fingertips stayed above the three knuckle patches through stance. The shoulder now sweeps about 22° and the elbow bends through 47–52° over the cycle. Under load, the wrist stays within 15° of its fitted forearm alignment. The fitted reach shortens each planted step from 0.320 m to 0.156 m on this rig. A quicker cadence keeps forward speed at about 78% of the previous walk. [Before and after](knuckle_walk_comparison.webp) · [Stride views](knuckle_walk.webp) · [Labeled contact surfaces](knuckle_contact.webp)

## Single-part motion

The fixtures retain the production mesh, skin weights and armature. Each check samples nine poses. Distances below are measured on the skinned surface.

| Fixture | Observation |
| --- | --- |
| [Elbow bend](elbow.webp) | The arm reaches 130° at full flexion. |
| [Foot roll](foot_roll.webp) | The toe rises at heel strike and the heel rises at toe-off. The lowest sole vertex stays within 3% of heel-to-toe length from the plane through the roll. |
| [Pincer grip](claw_grip.webp) | The fixed tip stays seated while the distance between the opposed tips falls from 54 to 11 mm. At the authored closed stop, the distal gripping surfaces have a 4.8 mm gap. |
| [Wing fold](wing_fold.webp) | The feathered wing loses 41% of its lateral extent as it folds, with the long primaries pointing aft along the flank. The most compressed local edge reaches 6.3% of its rest length at the fold. |

The mounted review exposed distal feathers passing through the torso at full stow. The animator now constrains each shaft before aligning the feather chord and rolls the gathered wing toward the fitted flank. The old stow produced 343 intersecting wing–torso triangle pairs outside the shoulder seat. The revised wing cleared the host in all nine poses, with 35 mm of clearance at full fold. The separate winged-biped fixture also cleared the torso during idle and walk.

## Animated export

The exporter samples the gait at 30 fps. Walk and run keys use linear interpolation in Blender so the motion between keys matches the imported GLB. The review rebuilds the GLB, matches imported vertices to the bind mesh across glTF seam splits, and measures the same material points at every frame and quarter-frame. Across the three runs and the knuckle walk, the largest skin-position difference was 0.00284 mm over 288 sampled poses. For vertices within 1% of leg length of the ground plane, the largest difference was 0.00105 mm.

## Reproduce

From the checkout root with Blender 4.3.2, run the four commands below to measure the isolated parts, matched runs and knuckle contacts, and regenerate the review sheets with animated GLB reimport checks.

```sh
blender -b -t 2 --python-exit-code 1 -P tests/phase_f_parts.py
blender -b -t 2 --python-exit-code 1 -P tests/phase_f_bipeds.py -- out/phase_f/bipeds.json
blender -b -t 2 --python-exit-code 1 -P tests/phase_f_knuckle.py
blender -b -t 2 --python-exit-code 1 -P tools/review_phase_f.py -- --out out/phase_f --check-glb
```

To regenerate the before-and-after loops, capture the previous gait from its checkout, then render both bakes with the revised review script. The loops match stride phase. The knuckle comparison labels the original and revised cycle durations.

```sh
review_script="$PWD/tools/review_phase_f.py"
git worktree add --detach /tmp/phase-f-baseline 3fad471
(cd /tmp/phase-f-baseline && blender -b -t 2 --python-exit-code 1 -P "$review_script" -- --save-bakes /tmp/phase-f-before-scenes)
blender -b -t 2 --python-exit-code 1 -P "$review_script" -- --out out/phase_f --compare-bakes /tmp/phase-f-before-scenes
```

The normal `pf.py test` suite includes the Phase F checks alongside the existing one-, two-, four-, six- and eight-support fixtures. The dedicated whole-body integration script exercises axial swimming, paddling, flight, glide and their applicable transitions through animation baking and export.

```sh
blender -b -t 2 --python-exit-code 1 -P pf.py -- test
blender -b -t 2 --python-exit-code 1 -P tests/blender/blender_locomotion.py
```
