# Phase F motion review

Verification record for shipped motion and export. Read for measured baselines and fixture commands when authoring or debugging motion; limits are summarized in [custom motion](../../docs/custom-motion.md#evaluate).

## Matched biped runs

The three fixtures use the same neutral trunk, legs, feet and run speed. Each row of a sheet shows the same stride from one camera. The remounted arms sit lower, have a rotated mount and use a 22–36° elbow range.

| Run | Side and oblique views | Arm behavior |
| --- | --- | --- |
| Armless | [Stride sheet](armless.webp) | The legs and torso complete the run. |
| Conventional | [Stride sheet](conventional.webp) | The elbow flexes through 56–88°. Both hands swing ahead of and behind their shoulders, opposite the same-side ankles. [Before and after](conventional_comparison.webp) |
| Remounted | [Stride sheet](remounted.webp) | The fitted elbow uses about 25–36° of its 22–36° range. It travels to both sides of the shoulder line as the hands counter-swing. [Before and after](remounted_comparison.webp) |

We sampled a steady stride at 48 phases per rig. The three runs produced identical pelvis, torso-roll, ankle and travel traces. Both feet were in swing for 10 samples, with five consecutive samples of measured ground clearance. The pelvis rose by 3.92% of leg length on average in flight relative to stance. The torso rolled through 3.02°.

The former run centered the ankle under the hip and left the loaded sole forward of the body. With the fitted sole centered, the two feet pass within 3% of leg length of the torso’s vertical centerline at midstance. The knees travel aft of the torso on push-off and forward in recovery.

A foot rolls from heel to sole to toe, so the loaded skin vertex changes during stance. The worst drift of a single loaded vertex was 0.64% of leg length. Registering successive contact points to the same footprint gave 0.81% across the entire stance, within the 2.5% limit. In both armed rigs, the exposed arm mesh cleared the torso and same-side leg at every sample. The collision check excludes the upper-arm portion seated in the neutral shoulder. [Per-rig measurements](bipeds.json)

## Weight-bearing hands

The four-support walk uses folded hands in front and plantigrade feet behind. The check tracks a skin vertex on the back of each supporting middle phalanx on the index, middle and ring fingers of both hands. Over two cycles, each hand lifted twice and landed twice as the trunk advanced 0.637 average support-limb lengths. The largest displacement of a planted vertex was below 0.0001% of forelimb length. Maximum height error was 0.27%, and each hand cleared 17% during swing. The thumb, little finger and tucked fingertips stayed above the three knuckle patches through stance. The shoulder now sweeps about 22° and the elbow bends through 47–52° over the cycle. Under load, the wrist stays within 15° of its fitted forearm alignment. The fitted reach shortens each planted step from 0.320 m to 0.156 m on this rig. A quicker cadence keeps forward speed at about 78% of the previous walk. [Before and after](knuckle_walk_comparison.webp) · [Stride views](knuckle_walk.webp) · [Labeled contact surfaces](knuckle_contact.webp)

## Whole-body posture follow-up

The comparisons below use the audited gait at `8a9c747` as their baseline. Measurements use the fitted leg length of each rig. The transition tests measure the world-space positions of the posed joints and supporting skin with root travel restored.

| Motion | Revised result and evidence |
| --- | --- |
| Walk ↔ run | Both direct clip selection and continuous driving preserve the loaded sole at the switch. On the first 1/60 s tick into run, the loaded-side wrist travels 4.1% of leg length, down from 77–79% on the continuous drive. Maximum registered first-stride drift is under 0.9% across both directions and both loaded sides. [Walk to run](walk_to_run.webp) · [Run to walk](run_to_walk.webp) · [Measurements](gait_transitions.json) |
| Eight-legged walk | Spreading the fitted footprints clears all neighboring legs while retaining the original 18-frame cycle and travel of 0.639 leg lengths. Across 72 quarter-frame poses, minimum sampled vertex-to-opposing-face distance is 1.81% of leg length. The six-legged control also cleared its neighbors. [Former collision at 42% stride](octopod_clearance.webp) |
| Feathered flight | At quarter upstroke, all 146 previously buried vertices now clear the flank by at least 61.0 mm. The shoulder stays seated through flight, glide and both transfers. The clearance check evaluates both wings on the baked mesh and at half frames after GLB reimport. The bat wing supplies a separate control. [Matched upstroke close-up](feather_flight_clearance.webp) · [Native GLB playback](feather_flight_native.webp) · [Measurements](feather_flight.json) |
| Pawed quadruped | Fixing the touchdown target and fitting the toe roll to the low pad surface reduced maximum loaded-point drift from 3.08% of leg length to 0.61% or less. The maximum height error through scheduled stance is 0.114%. The tests exercise both sides, several step sizes and a rig saved before pad support samples were recorded. [Baked comparison](pawed_walk_comparison.webp) · [Measurements](pawed_walk.json) |
| Humanoid walks | The standard character’s midstance sole centroid was 15.6% of leg length ahead of the pelvis. It now passes within 3.5% on both sides. The short-legged and ball-hip rigs pass within 2%. All three preserve heel-to-toe roll and opposite wrist swing. The ball-hip character lifts its unloaded paw early enough to keep the recovering knee flexed. [Standard](standard_walk_comparison.webp) · [Short-legged](short_legged_walk_comparison.webp) · [Ball hip](ball_hip_walk_comparison.webp) · [Measurements](humanoid_walk.json) |
| Single-leg hop | The stationary hopper extends its knee to 30° while the hoof is still grounded, tucks to 76° at the apex, and absorbs the landing at 78°. The regression samples the sole and knee at half frames and checks a live hop overlay during a walk. [Baked comparison](hopper_comparison.webp) |

After GLB reimport, the original and imported meshes agreed to within 0.0040 mm at 163 sampled baked frames across eleven whole-body clips. Eight left- and right-loaded transition trials agreed to within 0.0031 mm at 120 sampled frames. The feathered GLB also cleared the flank at all 264 sampled half frames, with a minimum measured gap of 3.40 mm.

The full suite exercises the ground fixes. Run the separate locomotion integration check for flight, glide, their transitions, and the axial and paddling swim controls. To compare the complete evaluated mesh surfaces against GLB imports at sampled baked frames, use:

```sh
blender -b -t 2 --python-exit-code 1 -P tests/blender/blender_locomotion.py
blender -b -t 2 --python-exit-code 1 -P tests/blender/posture_exports.py
```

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

The exporter samples the gait at 30 fps. Walk and run keys use linear interpolation in Blender so the motion between keys matches the imported GLB. The review rebuilds the GLB, matches imported vertices to the bind mesh across glTF seam splits, and measures the same material points at every frame and quarter-frame. Across the three runs and the knuckle walk, the largest skin-position difference was 0.00298 mm over 288 sampled poses. For vertices within 1% of leg length of the ground plane, the largest difference was 0.00116 mm.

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
