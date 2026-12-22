# Creature assembly verification

This records work done before the part library was removed. Its library
commands and scripts exist only in earlier revisions.

[Read the acceptance audit](acceptance.md) · [Try a paired edit](../../rust/docs/creature-assembly.md) · [Watch the matched walk](adaptive.mp4)

The Rust workflow builds, skins, animates, simplifies, bakes and reimports
a game GLB without Blender. The coordinated solver remains opt-in.
The [reviewed plan](../rust-creature-implementation-plan.md) and the audit
distinguish working operations from the physical and visual claims still
under review.

The continuation from 7ba1c9f is under review on [PR #55](https://github.com/nsb1014/globberator/pull/55).
See the [visual review](visual-review.md) for reimported flight, swimming,
pulse, grasp and six-leg motion, including a visible thigh crease.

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
| Four legs | 0.326 | 3 | +0.36 | 0.027 | <0.001 |
| Six legs | 0.413 | 4 | +2.58 | 0.152 | <0.001 |
| Brisk four legs | 0.704 | 2 | +19.09 | 1.222 | <0.001 |

Observed margins come from travel-compensated exported markers. The slow
walk uses the support hull. Weighting lateral transfer during sparse loading
raised the four-leg minimum from −0.21 mm at 7ba1c9f to +0.36 mm. This is
a small margin. The fitted skin can differ from its markers by about 5 mm.

The brisk walk uses measured center velocity and upcoming touchdowns.
Each upcoming patch contributes less the longer it takes to arrive, in
both planning and the independent GLB analysis. The earlier +51.67 mm
estimate counted future contacts at full weight. These measures differ.
The new estimate covers 24 samples including wraparound. Neither criterion
establishes stability on terrain, under friction limits or after a push.

The solver starts each correction from the previous knee swivels. A
same-side approach buffer affects candidate scoring while reported overlap
uses the original radii. The six-leg peak fell from 4.67 mm to less than
0.001 mm within the existing four passes. This still reaches 55° of swivel.
Opposite knees can now use the correction when they collide, which addresses
the 0.71 mm brisk hind-leg residual. The [six-leg phase plot](phases-six.png)
and [support sheet](support-six.png) show the imported sequence. Small
capsule residuals can coexist with substantial skin stretch.

### Skin and posture experiments

[Eight game exports](skin-trials.jsonl) isolate two ways to reduce the
visible crease. Each row records the exact recipe patch, GLB hash and worst
boundary. At 17 poses, each pair of dominant bones is scored by summing
absolute edge-length changes and dividing by its total rest edge length.
The maximum is over regions and poses. A value of 1 means the absolute
changes total the original length. Changing weights can also change the set
of edges. Compare these figures with the images and contact metrics.

| Choice | Four legs, peak strain | Six legs, peak strain | Observed cost |
| --- | ---: | ---: | --- |
| Coordinated template | 1.628 | 4.592 | The six-leg peak spans nine edges across the hind roots. |
| Higher stance | 1.402 | 4.385 | Six-leg speed falls from 0.413 to 0.410 m/s. |
| Diffuse weights throughout | 0.664 | 1.557 | Four-leg marker margin falls to −0.73 mm. Six-leg swept overlap rises to 8.19 mm. |
| Diffuse at trunk and upper limbs with higher stance | 0.597 | 1.302 | Four-leg margin falls to −1.64 mm. Six-leg swept overlap reaches 7.93 mm. |

All eight passed the five game gates. The two smoothing trials would be
poor choices on mechanical grounds despite the lower strain. For the
[four-leg study](posture-four.png), setting `motion.style.settle` to
−0.045 reduces planned drop from 53 to 35 mm at the same speed. The
[six-leg study](posture-six.png) uses −0.015 and reduces drop from 68
to 63 mm. Both retain positive sampled marker margins and sub-millimetre
proxy overlap. The bend remains visible, especially on the middle leg.
These are alternatives for the specific templates. Defaults are unchanged.

### Checking the Beagle warnings at 7ba1c9f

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
| Stance slip | 0.003475 | 0.317071 |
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

The [angular seam experiment](angular-seam-calibration.json) rotates the
penultimate key by 0.55 radians with closed endpoint poses. The measured
angular velocity gap in degrees per second went from 267 to 1,228 on
Beagle's tail tip, 83 to 944 on the moth's left forewing tip and 0 to 945
on the ray's tail tip. The three seeded joints were flagged. Eight other
paw and contact nodes on the unmodified Beagle also triggered warnings.
Treat this as an advisory screen for review. It has no calibrated population
false-positive rate.

## Catalog coverage

The [compressed matrix](catalog.json.gz) was generated on 965c241. I also
recomputed its engine digest from 124 input files. It records 3,882 geometry cases for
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

The earlier inspector change in e68affb affects diagnostic reporting.
A fresh catalog audit on that build matched every matrix field except
the engine fingerprint, including the 19 native reimports. One jumping-leg and two plantigrade cases needed a
voxel size of 75% of the original. Each row retains the coarser failure.
A coarse mesh with too few tip-owned vertices cannot establish contact.
The [earlier 149-case sweep](boundaries.jsonl) used cce12bc.

I reran the 228 cases during this continuation. The ledger matched byte for
byte, including the three coarse failures. The sweep used the 7ba1c9f
control assignments, which match the final matrix. It spanned the axial
offset and opposite-knee fixes. The sweep hosts have no nested axial parts
or coordinated walks. The matrix itself was generated on the final engine.

The [native game runs](native-game.jsonl) use default family controls on
reference hosts and no external editor. The verifier checked skin and UV
accessor counts and embedded base color, metallic-roughness and normal
images. It rendered four frames at each of three distinct levels per
family. Khronos reported zero errors or warnings on all 19 selected builds.
This is separate from the five-gate showcase test.

Eighteen fit a 256 px atlas. The urchin needed 512 px for 3,320 charts.
The default lower levels both stopped at 10,556 triangles. The verifier
keeps both observations and requests 20,000, 15,278 and 10,556 triangles
for a distinct middle level. These are retries in the verification tool.
The exporter still honors explicit atlas and LOD requests and can fall
short of simplification targets. See the runner.

Boundary sampling found substantial motion on some fixtures. For example,
the segmented tail has edges between the head and a tail segment on its
reference host. A successful reimport can expose a bad fusion. The rigid
urchin has no cross-owner edge to score. Its empty region list cannot
establish seam quality.

## Delivery evidence

[Checked deliveries](delivery-checks.json) include the full six-leg flags
and the three 256 px showcase hashes. The Rust run used a six-leg mechanical
walk brief with no reference or standard. I reviewed the rest views and
eight walk poses before accepting the candidate for this regression.
The [game GLB](six-leg/creature.glb) matches the independent checked build.
The [review MP4](six-leg/review.mp4) decoded all 47 frames at 30 fps.
See the [contact sheet](six-leg/contact_sheet.png) and [recipe](six-leg/recipe.json).
There are 11 rest fusion, seven range and two deformation warnings, plus
17 informational findings. The crouch, close projections and upper-leg
folds still need visual review. No species or production approval is implied.

The 256 px Beagle, moth and ray checks matched the earlier hashes with zero
Khronos errors or warnings. Beagle used the build before the axial offset
correction, which did not change its output. The reviewer independently
confirmed compatibility through 6515683. The later opposite-knee correction
only applies to coordinated walks.

### Integration checks on 965c241

- [Agent edits](agent-edits.jsonl) exercise both transports against temporary files. Valid edits wrote identical recipes with four planned supports. Incompatible and stale requests produced matching errors and left no candidate.
- The workspace showcase regression also passed with 256 px textures for Beagle and 1024 px for moth and ray, using eight ambient occlusion rays.

### Earlier runs through 7ba1c9f

- [Game delivery](delivery.json) records artifact hashes, gates, map conventions and full warning text. Beagle, moth and ray passed all five game checks at 256 px. Their engine warnings total 26, 11 and 2 respectively. Most concern rest fusion, local deformation and joint range. The template has 14 warnings. These are separate from Khronos validator results.
- An isolated build of 96f1950 and the continuation produced the same default Beagle game GLB, SHA-256 `d2b569d1fa86930384a1ab49b54b409d2efd735af07dd413bd0f8c104c4066e6`. The dense legacy walker controls compare complete BIN chunks and clip duration and channel count. All three opt-in dense fixtures were byte-identical with one and two Rayon threads. The biped retained its legacy animation.
- Rust-only `run init`, `candidate`, `accept` and `finish` used the four-leg mechanical fixture without a reference standard. The review covered the rest side and oblique views and eight side poses. The three-LOD GLB matched a separate checked build. The review MP4 contains 48 frames at 30 fps. The radial bell study also listed and baked `pulse` through the non-axial core and passed its game checks.

### Revision coverage

The current skin trials and the six-leg delivery used engine code at
08236fb. Both coordinated slow game GLBs matched byte for byte on 965c241.
The native probes span that opposite-knee change and use no coordinated
walk. Earlier results above are identified by their source revisions.

## Verification runs

[Individual test results](tests.json) include the 96f1950 baseline
(111 passed, one ignored) and the continuation runs. Source IDs
identify the corresponding code under test. From `rust/`, use each
run's `reproduce` command after fetching locked dependencies.

At 965c241 the full locked release workspace passed 156 tests with
zero failures. The single ignored historical rescreen is described below.
The run includes the opposite-knee regression, tail root and mid-chain
checks, mirror tolerance, animated child mount, and both calibration ledgers.
The optional Blender 4.3.2 handoff tests and local launcher test also passed.
Cargo reported unused workspace metadata and a future compatibility warning
for nalgebra 0.26.2.

The earlier locked release workspace run matching a21449d reported 138 passed and
zero failures. The historical `rescreen_neutral_flags` test was skipped
because it needs the earlier `GB_FIT_BASELINE_LOG`. The subsequent
inspector, foreleg separation and graded calibration changes were checked
with a separate run of the 52 gb-tools library tests, four behavior tests
and one foreleg test on the code in e68affb. All 57 passed. These
runs overlap. On e68affb, the walk verification script reproduced the
walk ledger and all three coordinated game GLBs byte for byte.

The CLI and MCP checks were repeated at 965c241. The
preview revision changed with the engine fingerprint. Both transports
still agreed on the candidate and the two negative cases. Verified
search accepted the regenerated matrix for the sampled foot hoof at size
0.4 and excluded size 0.400001. The 7ba1c9f matrix returned no verified
hit with the new engine.

## Reproduce from the repository root

Use a fresh directory. Full validator evidence requires the locked
Khronos package in `rust/tools`. Video uses ffmpeg. Adjust the binary path
for a custom Cargo target directory.

```sh
out=$(mktemp -d)
bin=rust/target/release/globberator
npm ci --prefix rust/tools
(cd rust && cargo build --release --locked)
(cd rust && GB_NATIVE_EXPORT_LEDGER="$out/native.json" GB_CONTACT_LEDGER="$out/calibration.json" GB_ANGULAR_SEAM_LEDGER="$out/angular.json" cargo test --locked --release --workspace --no-fail-fast)
"$bin" catalog audit --seed 55 > "$out/catalog.json"
"$bin" search hoof --socket foot --evidence "$out/catalog.json" --verified attachment
python3 rust/tools/native_export_sweep.py "$bin" "$out/catalog.json" --combined > "$out/combined.jsonl"
python3 rust/tools/verify_native_game.py "$bin" "$out/catalog.json" > "$out/native-game.jsonl"
python3 rust/tools/verify_agent_edits.py "$bin" --audit "$out/catalog.json"
python3 rust/tools/verify_walks.py "$bin" "$out/controls" > "$out/walks.jsonl"
python3 rust/tools/compare_walks.py "$bin" "$out/controls" "$out/adaptive.mp4"
python3 rust/tools/compare_walk_skin.py "$bin" "$out/controls" "$out/trials" > "$out/skin-trials.jsonl"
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
