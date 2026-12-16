# Creature assembly verification

[Read the acceptance audit](acceptance.md) · [Try a paired edit](../../rust/docs/creature-assembly.md) · [Watch the matched walk](adaptive.mp4)

The Rust workflow builds, skins, animates, simplifies, bakes and reimports
a game GLB without Blender. The coordinated solver remains opt-in.
The [reviewed plan](../rust-creature-implementation-plan.md) and the audit
distinguish working operations from the physical and visual claims still
under review.

## What changed on the walkers

[The walk ledger](walks.jsonl) includes the old controls and the new
schedules, corrections, support checks and reimport measurements.
The side and oblique comparison runs at 30 fps for three strides. Both
columns use the same template, camera settings, duration and 0.325638 m/s
travel speed. The legacy column is on the left. Both walks crouch more
than the rest pose. The new walk changes the sequence and timing of the
feet. Its nearly level trunk and restrained tail still require a style
decision. No animal reference was supplied for this mechanical fixture.

![Four-leg support and inferred center of mass](support.png)

[Phase plot](phases.png) · [Earlier comparison](walk.mp4)

| Template | Speed, m/s | Fewest planned supports | Worst observed margin, mm | Peak stance drift, mm | Peak swept capsule overlap, mm |
| --- | ---: | ---: | ---: | ---: | ---: |
| Four legs | 0.326 | 3 | −0.21 | 0.027 | <0.001 |
| Six legs | 0.413 | 4 | +2.58 | 0.150 | 4.67 |
| Brisk four legs | 0.704 | 2 | +51.67 | 1.222 | 0.71 |

Observed margins come from travel-compensated exported markers. The slow
walk uses the support hull. The brisk walk uses the predicted capture
point, measured center velocity and upcoming touchdowns. These proxies
answer different questions. The planner accounts for foot width, so its
positive planned margin can coexist with the small negative marker margin
above. The brisk run initially reached −42.19 mm. Accounting for transfer
velocity and damping the transfer at high cadence improved the same
fixture. Its final 24 observations include wraparound at the loop boundary.

On six legs, footprint planning alone missed crossing middle and rear
knees. Allowing the bend plane to rotate about the hip-to-ankle line
reduced the swept residual from 0.16453 to 0.00965 recipe units. The
solver hit the 55° swivel cap. Review knee shape and skin distortion at
the reported frame. This is a residual proxy overlap. Marker planting does
not establish clearance of the deformed mesh. In the two slow walks,
peak skin-to-marker separation across the three LODs was about 5 mm.

### Checking the Beagle warnings

With `motion.wholeBody` enabled, dense `inspect` reports four vertices
per event on opposite forelegs. A [separation test](../../rust/crates/gb-tools/tests/foreleg_clearance.rs)
takes every triangle with at least one corner dominated by each named bone.
The left and right patches occupy disjoint lateral intervals at both peaks
and at all 48 sampled phases. The last column is a lower bound on distance
between the two patches, in recipe units.

| Lower arm and opposite upper arm | Time, s | Vertex | Reported exit depth | Lateral gap |
| --- | ---: | ---: | ---: | ---: |
| Left and right | 0.063598 | 50998 | 0.2741 | 0.137980 |
| Right and left | 0.445183 | 50985 | 0.2730 | 0.138142 |

The median vertices carry weights from their own lower and upper arm,
spine and chest only. Their normals pass through the body and exit on
the opposite shoulder. The six-direction estimate attributes the exit
to that shoulder. Sampling 1,024 additional directions found exits on
the same forearm as close as 0.00550 and 0.00368 respectively. The
reported depths overstate the local problem. The warning remains visible
because a local fold still warrants inspection. The updated [inspector
output](ray-exits.json) labels each of these events `distantRayExit`.
The event records the separating axis and lower bound at the peak. The
original depth and severity remain available to existing callers. This experiment does
not exclude intersections elsewhere or between samples.

Tracing the secondary solver's minimum gap identified the first tail
span (`tail_0` to `tail_1`) and the pelvis-to-spine1 span. Their mount
overlap was 0.069499 recipe units before and after spring blending.

## Controls and faults

The [contact experiment](contact-calibration.json) adds an identical
world-space pulse to the fore-left socket, heel and toe after baking.
It compares reimported markers to the unmodified version of each clip.
The fixture set consists of Beagle, four legs, six legs and brisk four
legs. The screen is 0.08 of the same leg's length.

| Metric | Highest control | Lowest injected fault |
| --- | ---: | ---: |
| Stance slip | 0.003476 | 0.317071 |
| Ground penetration | 0 | 0.271123 |

The same fixtures also underwent 24 single-axis tests. Each pulse moved
the markers horizontally or down by a fraction of the leg length. The
screen measures displacement during stance or below ground, which can be
smaller than the imposed pulse. Every reported finding identified the
intended foot, axis and frame. The other axis stayed quiet.

| Imposed pulse | Slip warnings | Penetration warnings |
| --- | ---: | ---: |
| 4% | 0 of 4 | 0 of 4 |
| 10% | 2 of 4 | 3 of 4 |
| 20% | 4 of 4 | 4 of 4 |

At 10%, the two slow templates measured 7.07% and 6.70% slip. Beagle
measured 7.58% penetration. These three injections fell below the 8%
screen. The larger faults separate on these fixtures, but smaller ones
do not consistently trigger a warning. The screen remains advisory.
No species reference or broad morphology sample is available.
[Inspection](../../rust/docs/inspect.md) describes
the frozen flexible trunk, rigid control, tail excursion and equal-endpoint
velocity fault. The latter two remain advisory. Structural checks cover
missing markers, invalid skin data, sampled authored bends and loop poses.

## Catalog coverage

The [compressed matrix](catalog.json.gz) records 3,882 geometry cases for
328 families. The 40 tips advertise 47 distinct tip/socket combinations.
Exercising every sampled control on both sides gives 472 mirrored placement
rows. Another 11 rows exercise native limb terminals with reference tips,
for **483 placement rows**. Each terminal also rejects an incompatible tip.
The audit includes 1,345 surface host placements, 191 limb layouts and 60 core
layouts. Those counts describe different probes and should not be added
to the geometry total.

The [limb export ledger](native-export.json) covers 15 native limb pairs.
The matrix covers all 19 native limb and core constructors and samples
their moving, skinned dense reimports at nine times. The largest coordinate difference was 0.00000024 m. These checks
cover the export path and leave action quality open for review. Reach
and grasp are one-shot actions. Their endpoint offsets of about 33 mm
are recorded even though these clips do not request a loop.

The [combined sweep](combined.jsonl) deduplicates the 251 native layout
rows by family and exact control assignment. It built and rendered
228 distinct dense GLBs during integration, with four reimported frames
per asset. Khronos reported zero errors and warnings on the
successful builds. I repeated all 228 cases on 5e7669d and matched every
record, including the three initial coarse failures. This comparison
covers the recorded controls, clip, voxel, counts, diagnostics and
validator results. It does not compare all 228 GLBs byte for byte.

The subsequent inspector change in e68affb affects diagnostic reporting.
A fresh catalog audit on that build matched every matrix field except
the engine fingerprint, including the 19 native reimports. One jumping-leg and two plantigrade cases needed a
voxel size of 75% of the original. Each row retains the coarser failure.
A coarse mesh with too few tip-owned vertices cannot establish contact.
The [earlier 149-case sweep](boundaries.jsonl) used cce12bc.

## Delivery evidence

- [Agent edits](agent-edits.jsonl) exercise both transports against temporary files. Valid edits wrote identical recipes with four planned supports. Incompatible and stale requests produced matching errors and left no candidate.
- The workspace showcase regression also passed with 256 px textures for Beagle and 1024 px for moth and ray, using eight ambient occlusion rays.
- [Game delivery](delivery.json) records artifact hashes, gates, map conventions and full warning text. Beagle, moth and ray passed all five game checks at 256 px. Their engine warnings total 26, 11 and 2 respectively. Most concern rest fusion, local deformation and joint range. The template has 14 warnings. These are separate from Khronos validator results.
- An isolated build of 96f1950 and the continuation produced the same default Beagle game GLB, SHA-256 `d2b569d1fa86930384a1ab49b54b409d2efd735af07dd413bd0f8c104c4066e6`. The dense legacy walker controls compare complete BIN chunks and clip duration and channel count. All three opt-in dense fixtures were byte-identical with one and two Rayon threads. The biped retained its legacy animation.
- Rust-only `run init`, `candidate`, `accept` and `finish` used the four-leg mechanical fixture without a reference standard. The review covered the rest side and oblique views and eight side poses. The three-LOD GLB matched a separate checked build. The review MP4 contains 48 frames at 30 fps. The radial bell study also listed and baked `pulse` through the non-axial core and passed its game checks.

## Verification runs

[Individual test results](tests.json) include the 96f1950 baseline
(111 passed, one ignored) and the two continuation runs. Source IDs
identify the corresponding code under test. From `rust/`, use each
run's `reproduce` command after fetching locked dependencies.

The locked release workspace run matching a21449d reported 138 passed and
zero failures. The historical `rescreen_neutral_flags` test was skipped
because it needs the earlier `GB_FIT_BASELINE_LOG`. The subsequent
inspector, foreleg separation and graded calibration changes were checked
with a separate run of the 52 gb-tools library tests, four behavior tests
and one foreleg test on the code in e68affb. All 57 passed. These
runs overlap. On e68affb, the walk verification script reproduced the
walk ledger and all three coordinated game GLBs byte for byte.

The CLI and MCP checks were repeated after the inspector change. The
preview revision changed with the engine fingerprint. Both transports
still agreed on the candidate and the two negative cases. Verified
search accepted the regenerated matrix and excluded its predecessor.

## Reproduce from the repository root

Use a fresh directory. Full validator evidence requires the locked
Khronos package in `rust/tools`. Video uses ffmpeg. Adjust the binary path
for a custom Cargo target directory.

```sh
out=$(mktemp -d)
bin=rust/target/release/globberator
npm ci --prefix rust/tools
(cd rust && cargo build --release --locked)
(cd rust && GB_NATIVE_EXPORT_LEDGER="$out/native.json" GB_CONTACT_LEDGER="$out/calibration.json" cargo test --release --locked --workspace)
"$bin" catalog audit --seed 55 > "$out/catalog.json"
"$bin" search hoof --socket foot --evidence "$out/catalog.json" --verified attachment
python3 rust/tools/native_export_sweep.py "$bin" "$out/catalog.json" --combined > "$out/combined.jsonl"
python3 rust/tools/verify_agent_edits.py "$bin"
python3 rust/tools/verify_walks.py "$bin" "$out/controls" > "$out/walks.jsonl"
"$bin" inspect "$out/controls/enabled-2.json" --glb "$out/controls/game-2/creature.glb" --clips walk --video --out "$out/review"
```

The optional Blender checks passed with Blender 4.3.2. The isolated paw
edit exercises a 0.27 radian change at 25 phases and checks the idle tracks.
The moth test covers game delivery and the editable round trip.

```sh
python3 -m unittest tests.test_local_engine
python3 tests/fk_handoff.py
python3 tests/local_handoff.py
```
