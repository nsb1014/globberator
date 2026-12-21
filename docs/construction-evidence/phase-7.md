# Phase 7 acceptance: composable motion and deformation repair

Evidence for [phase 7 of the construction roadmap](../construction-roadmap.md#phase-7).
Every check runs from a repository checkout with Cargo, Node and the Three.js
version pinned in `rust/tools`. No CI, packaging or browser is involved. The
workflow is described in [motion capability, gaits, typed ops and audits](../../rust/docs/motion-ops.md).

```sh
npm ci --prefix rust/tools
cargo test --manifest-path rust/Cargo.toml --locked --release --workspace
cargo build --manifest-path rust/Cargo.toml --locked --release -p gb-cli
rust/tools/phase7_evidence.sh rust/target/release/globberator work/phase7-evidence
```

The script runs the phase 7 tests and the legacy controls with their scratch
directories inside `WORK_DIR`, so every recipe and serialized GLB the tests
assert on stays there. It then reads those files back through the command
line (`motion plan`, `motion audit`, `motion deform`, `motion deform --diagnose`), through the Three.js
playback reports, and through a separate Three.js reading of the swimmer's fin
tips. Nothing it writes is committed: the crop sheets and the body-transfer
image named below are written under `WORK_DIR`. The values below are from
checkout `1070cc4` (the last code change of the follow-up), node v22.23.5 and
three 0.180.0. The workspace suite had 305 passed, 0 failed and 1
ignored; the motion tests and legacy controls were rerun on the final test
file (22 and 3 passed). The ignored test predates Phase 7, and both Phase 7
deferral tests now run. `4a8e21a` was the first follow-up change; `1070cc4`
adds the review fixes below. This page changes no code.

## The rigs

- **Hexapod** (`rust/crates/gb-tools/tests/fixtures/phase7/hexapod.recipe.json`):
  - It starts from the phase 1 six-leg capture (`legacy/six_leg.recipe.json`), with two changes:
    - The capture's middle limb is the generator leg, which sinks 2–4 cm below the ground in the capture itself. It is replaced by a copy of the foreleg mounted at `r3 → r4`.
    - All three leg pairs get `bendLimits [0, 150]`.
  - The ground gate passes on every clip.
  - It has two authored strides: `stride_short` and `stride_long` (tripod groups, duty 0.6, 1.2 Hz, stride 0.30 and 0.55).
- **Curved swimmer**: the phase 4 slice with a `cruise` clip on its `swim` base. A travelling `wave` on the spine is added, and an `oscillate` on each of the four fin bones folds the fin tips together once per cycle.
- **Legacy controls**: the phase 1 quadruped and six-leg fixtures, unchanged.

## One route for plan, discovery and bake

The plan discovers the hexapod's support structure:

- pairs, tail to head: `hind`, `middle`, `fore`;
- alternating tripods: `[hind_L, middle_R, fore_L]` and `[hind_R, middle_L, fore_R]`.

`animations list` reads the same route. Every clip's `report.json` repeats it under `dispatch`:

| Clip | Engine | Plan reason | Baked reason | Duty | Rate | Stride | Speed | Min support |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| walk | animator | stock animator | stock animator | — | — | — | 1.042 | 3 |
| trot | animator | support groups | support groups | 0.54 | 1.837 Hz | — | 0.985 | 3 |
| stride_short | animator | support groups | support groups | 0.60 | 1.2 Hz | 0.30 | 0.36 | 3 |
| stride_long | animator | support groups | support groups | 0.60 | 1.2 Hz | 0.55 | 0.66 | 3 |

The trot is generated from the alternating groups (`motion.generatedGait`).
The schedule is feasible, and the planner trims the speed to 0.985.

In the legacy fixtures, the phase 1 six-leg capture now trots on support groups, and its pinned plan in `legacy/expect.json` changes for that clip alone:

- its `sniff` stays on the quadruped engine, with `motion.legacyFallback`;
- `motion.legacyFallbackSharedRole` warns that `middle_L` and `middle_R` carry the foreleg role and copy the forelegs' controls with no phase of their own;
- the quadruped keeps the quadruped engine for `trot` and `sniff` and reports `motion.legacyFallback` for both.

## A staggered six-leg gait without the four-leg fallback

Footdown phases in the exported GLB:

| Clip | Footdowns |
| --- | --- |
| trot | `fore_L` `hind_L` `middle_R` at 0.0; `fore_R` `hind_R` `middle_L` at 0.5 |
| walk | `hind_L` 0.0, `fore_R` 0.391, `middle_L` 0.453, `hind_R` 0.5, `fore_L` 0.891, `middle_R` 0.953 |

Each tripod lands together, and the two tripods land half a cycle apart. At least three feet are always down. The trot audits clean.

## Two measured strides on one rig

The audit measures the serialized GLBs:

| Clip | Requested | Root motion (root translation) | In place (planted contact speed) | Rate |
| --- | --- | --- | --- | --- |
| stride_short | 0.30 | 0.3000 (0.1447 m) | 0.2931 (0.1413 m) | 1.200 Hz |
| stride_long | 0.55 | 0.5500 (0.2652 m) | 0.5431 (0.2619 m) | 1.200 Hz |

Strides are in recipe units per cycle. Both builds audit clean. In place, the contact-speed measurement reads 1–2 % short, inside the test's 5 % allowance. Root motion is exact.

A request of 0.6 exceeds what the legs reach at this rate. The plan reports it as clamped, and the measured stride is 0.485.

## Curved swimmer: axial wave and folding fin tips

- `cruise` routes as `authored base`. Its ops run in cycle phase, in the order `wave`, `fold_a_L`, `fold_b_L`, `fold_a_R`, `fold_b_R`, with no conflicts.
- The audit is clean, and the loop closes to 1e-4.
- Every spine bone sways.

Three.js reads the gap between each fin pair's tips over the cycle, in metres:

```
L 0.149 0.161 0.171 0.178 0.180 0.178 0.171 0.161 0.149 0.136 0.126 0.119 0.116 0.119 0.126 0.136 0.149
R 0.152 0.163 0.172 0.178 0.180 0.178 0.172 0.163 0.152 0.141 0.131 0.125 0.123 0.125 0.131 0.141 0.152
```

The rest gap is 0.180. The tips close to 64 % (left) and 68 % (right) of it, then reopen.

## Seeded faults: specific findings with chain and time

All seeded clips use the hexapod at stride 0.30. The unseeded `stride_short` in the same GLBs is the rigid control, and it stays clean in both builds.

| Seed | Build | Findings |
| --- | --- | --- |
| `slip`: overlay drags `fore_paw_L` 0.08 forward mid-cycle | in place and root motion | one `slip`, chain `fore_L`, 0.0195–0.4883 s, drift 0.0395 m in travel space |
| `doubled`: overlay adds 0.3 pelvis travel per cycle on top of the root | root motion | one `doubledRoot`, chain `root`, 0.0195–0.4883 s. Three supports (`fore_L`, `hind_L`, `middle_R`) travel with the root: ratio 1.13–1.14, direction cosine 1.0. Over that window the pelvis moves 0.0999 m relative to the root, along it, against the root's 0.0814 m. The other tripod, planted across the loop seam, moves against the root (cosine −1.0). It is reported as three `slip`s with `againstRoot`, not as a doubled root |
| | in place | six `slip`s, one per support, each in its own stance window: the same fault without a root to compare against |
| `reversed`: override op holds `middle_lower_L` 45° past straight | in place and root motion | `reversedAxis`, chain `middle_L`, joint `middle_lower_L`, 0.0–0.8333 s (the whole clip), peak −45.0°, plus the `slip` it causes on the same chain, 0.4362→0.0716 s (wrapping) |
| `clash`: `compress` and `oscillate` on `middle_L` overlapping 0.4–0.6 s | build | refused with `motion.conflict: clip clash: chain middle_L bone middle_lower_L is written by "a" and "b" during 0.4–0.6 s; …` |
| | audit with `--recipe` | one `conflict`, chain `middle_L`, 0.4–0.6 s, ops `a`, `b` |
| `kick`: 4 keys per second, a straight leg swinging through the ground | in place | four `betweenKeyCrossing`s, chain `middle_L`, one per key interval (0–0.25, …, 0.75–1.0 s), 3.1 cm below the ground at the midpoint and clear at the keys |
| `kick` keyed at 30 per second (control) | in place | four `keyPenetration`s, chain `middle_L`, each a run of two keys already 3.9 cm below the ground, and no `betweenKeyCrossing`; plus a `slip` |

A `doubledRoot` is claimed only when two or more supports agree. One support that moves with the root stays a `slip` and carries the comparison under `hypothesis`; the single dragged paw above is such a control (ratio 0.455, so it is not mistaken for the root).

The reversed knee needed one fix. An op adds to the walk's knee rotation, so a bias measured from rest only straightened the knee and never reversed it. `blend: "override"` now replaces the base clip's rotation over its envelope, so the angle counts from rest.

## Secondary motion: bounded, locked, residual when the budget runs out

| Clip | Tail springs | Correction |
| --- | --- | --- |
| stride_short | blend 0.125, peak 1.25°, bound by `loop velocity` | 4 of 4 passes, budget exhausted; residual: planted error 1e-16, reach error 0, limb penetration 0.012 recipe units (`hind_L`/`hind_R`) |
| locked (`lock` op on the tail) | 4 bones blocked, owner `lock`, peak 0 | same |
| waved (an `oscillate` on the tail) | 4 bones blocked, owner `typed op`, peak 0 | same |

Before this phase, springs could add motion on top of an op-driven tail. A bone written by an op, or locked, is now reserved, together with the bones above it.

## Weight repair rechecked on every LOD

Three builds of the hexapod with LODs 6000/3000/1200 triangles:

- **clean**: unpainted.
- **seeded**: `skin.paint` sets `middle_lower` to 1 within 0.6 bone lengths of the knee.
- **repaired**: the seed, then a `smooth` (40 iterations, strength 1, within 0.9 bone lengths, along ±0.7).

`motion deform` reports the knee's p99 triangle area stretch over every key of `walk` and `trot`, as left/right:

| LOD | Clean | Seeded | Repaired | Weight change vs seeded |
| --- | --- | --- | --- | --- |
| LOD0 (6000) | 1.25 / 1.18 | 2.74 / 2.64 | 1.30 / 1.39 | 100 of 2683 matched vertices |
| LOD1 (3000) | 1.64 / 1.25 | 1.58 / 2.82 | 1.45 / 1.58 | 38 of 1104 |
| LOD2 (1200) | 1.91 / 1.45 | 1.83 / 1.91 | 1.68 / 1.94 | 3 of 342 |

The test accepts the repair because:

- on every LOD, the worst knee is within 1.2× the clean build;
- the seeded fault shows on LOD0 and LOD1, and the repair improves both;
- outside the middle legs and the trunk, the weight change stays under 5 % of the total.

Two problems found here changed the test:

- **The region size was wrong.** `within` counts bone lengths, and the first seed and repair (1.2 and 1.5 lengths) reached the trunk and the neighbouring legs. At full density they changed weights on every leg.
- **Simplification moves with the weights.** Across twelve nearby repair settings, the worst knee on LOD2 landed anywhere from 0.82× to 1.98× the clean build. One repair that fixed LOD0 made the LOD2 knee 2.6× worse than clean. The seeded fault itself does not show on LOD2: 1.91 against a clean 1.91. A repair therefore has to be rechecked on every LOD.

The report keeps the remaining hind-thigh change visible: one vertex, 0.067 moved between `hind_upper_L` and `hind_lower_L`.

`corrections` reports weights and twist as supported. Auxiliary bones and corrective shapes are reported as unsupported, with the reason.

## Targeted diagnosis of one seeded fault

This follows the agent review workflow in the roadmap amendment [`ca1dcf3`](https://github.com/nsb1014/globberator/blob/ca1dcf3/docs/construction-roadmap.md#agent-review) (this branch does not have that anchor yet): baseline, locate, change one control, compare at the same pose and camera, undo and verify recovery. The fault is the weight seed from the previous section (`middle_lower` painted to 1 within 0.6 bone lengths of the knee).

The command, with the flags the test and the evidence script pass:

```sh
motion deform GLB --diagnose DIR --recipe seeded.json --clips walk,trot --bones middle_lower_L,middle_lower_R
```

This is a **targeted** diagnosis. The agent narrows the search to the two knees and two gaits it suspects. Inside that filter the tool picks the clip, key, bone, interval and region by the highest owned-triangle stretch. The filter is not automatic localization. Without the filters, on the same seeded LOD0 GLB, the tool selects `stride_short`, bone `hind_upper_L`, chain `hind_L`, 0.6901 s, and also calls the cause weights. I have not changed the ranking, and no unfiltered regression is claimed. The evidence script prints this result beside the targeted one. Each run writes `diagnosis.json` and one crop sheet, `diagnosis.png`.

**Location**

| Field | Value |
| --- | --- |
| Clip, LOD | `trot`, `Hexapod_LOD0` |
| Bone, chain | `middle_lower_R`, `middle_R` |
| Worst sample | 0.4083 s, with keys at 0.4000 s and 0.4167 s on either side |
| Affected interval | 0.0000–0.5444 s: every key of the clip is above the threshold (halfway between no stretch and the peak) |
| Mesh region | 64 triangles, centred at [-0.0718, 0.2560, -0.1263] at rest, radius 0.046 m |
| Weights in the region | `middle_lower_R` 0.64, `middle_upper_R` 0.35 |

**Cause.** Three indicators are reported. A score above 1 is a candidate cause.

| Indicator | Measure | Score |
| --- | --- | --- |
| weights | median weight jump across a region edge 0.965, against 0.029 over the whole bone | 2.76 |
| geometry | region aspect 4.18, against the mesh's 2.64 | 0.53 |
| motion | knee 75.0° from rest, largest key step 2.2°, no audit `reversedAxis` or `jointLimit` on the chain | 0.05 |

The likely cause is the weights. The editable control is `skin.paint` with `smooth` on `middle_lower` (40 iterations, strength 1, within 0.9 bone lengths).

**Crops.** The sheet has five matched crops:

- the rest surface, with the region in pink;
- the `middle_lower_R` weight overlay, which shows a hard seam at the knee;
- triangle stretch at the previous, worst and next samples, with the bone path drawn in blue.

The three posed crops share one camera on the posed region. The rest crop uses the same camera, shifted to the region's rest position.

**One reversible edit.** `--like` reads the previous diagnosis back. It then measures the same clip, the nearest keys, the same region and the same camera.

| Build | p95 stretch, prev / worst / next | Change | Key shift |
| --- | --- | --- | --- |
| seeded (baseline) | 2.613 / 2.599 / 2.590 | — | — |
| seeded + smooth (edit) | 1.530 / 1.539 / 1.518 | −1.08 / −1.06 / −1.07 | 0.0004 s |
| seed restored (undo) | 2.613 / 2.599 / 2.590 | 0 / 0 / 0 | 0 |

The undo build is byte-identical to the seeded build. After the edit the sheet keeps the same framing, and the stretch heat at the knee drops from red to green. A weight edit changes the simplified mesh, so the nearest key times move by up to 0.0004 s. The report gives that shift rather than claiming identical samples.

## Six-leg body transfer

`inspect RECIPE --clips trot` now writes `body-0.png` beside its frames, and adds `bodyTransfer` to `playback.json`. The image has:

- front and side views of the creature, with pelvis (orange) and chest (blue) paths magnified ×5 after removing the forward drift;
- one timeline with each foot's planted interval and the lateral, vertical and forward traces of both paths, with gridlines every 25 % of the cycle.

For the hexapod trot:

- **Support.** Three to six feet are down. The tripods overlap for about 5 % of the cycle at each change.
- **Lateral.** Each tripod's stance shifts the body about 1 mm towards its two-foot side, and the body crosses over during the overlap.
- **Vertical.** The body rises through each stance and dips at the exchange.

| Path | Lateral | Vertical | Forward |
| --- | --- | --- | --- |
| pelvis | 1.4 mm | 15.7 mm | 1.7 mm |
| chest | 2.0 mm | 16.4 mm | 1.8 mm |

The walk shows no lateral sway at all. This is recorded for the author, not gated: the roadmap leaves the amount and character of sway to them.

## Review items from the PR #65 comments

Each runs in `phase7_evidence.sh` and, where noted, in `motion_v7.rs` or `legacy_controls.rs`.

**Gait schedule** (`gait_schedule_is_checked_at_contact_boundaries`). Support gaps are now found at each support's touchdown and liftoff phase, not on a grid.

| Gait on the hexapod | Result |
| --- | --- |
| two alternating groups, duty 0.4999 | refused: two intervals with no support, the first [0.4999, 0.5] |
| the same with `aerial: true` | accepted, intervals [0.4999, 0.5] and [0.9999, 1.0] |
| duty 0.5 | accepted, no gap |
| duty 0.03 or 0.97 | refused: outside the 0.05–0.95 range the walk solver bakes. The solver used to clamp silently |

The `aerial` case is checked in the plan only. No aerial gait has been baked and played.

**Gallop compatibility** (`six_leg_gallop_keeps_the_legacy_fallback`). The new route required exactly two support pairs for `gallop`. It now keeps the old fallback for recipes with foreleg and hindleg roles, as at `bf874d9`. `trot` still uses support groups on three or more pairs. On the phase 1 six-leg recipe with `gallop` requested, the plan reports the quadruped engine with `motion.legacyFallback` and `motion.legacyFallbackSharedRole`, and the baked clip matches a capture made with the `bf874d9` engine (`legacy/six_leg_gallop.expect.json`: every rig node at every key, within 1e-5).

**Typed contacts** (`typed_contacts_are_checked_against_the_baked_pose`). `plant` and `release` were labels appended to the baked stance, so a plant during base swing advertised a foot that was not held. They are now checks, not solvers:

- With bone tracks or typed ops, stance is measured again on the final pose. An edit can lift a support the base clip planted. It cannot plant one.
- The clip's footfall events come from that stance only. The audit and the Three.js plant and release samples read the same events.
- Plant `fore_L` from 0.1 to 0.5 beside a tail sway: verified, 25 frames, height 0, drift 0. The audit is clean.
- Plant `fore_L` at 0.7 where the base clip swings it: refused with `motion.typedContact`, naming the op, the support, the time and "the base clip swings it there".
- Plant `fore_L` and add a 25° spine pitch that lifts it: refused, naming the pitch op as the cause.

**Not a hold.** A typed plant does not hold a foot. A foot the base clip does not plant is refused, not corrected.

**Local outward direction** (`clearance_outward_follows_the_mount_frame`). The swing clearance and the stance-width lift used world X as outward. They now use the support's mount frame lateral axis, carried by the posed spine bone, and chains report it as `mountLateral`. On the hexapod migrated to version 2 and turned 45°, `mountLateral` is [0.7071, 0, −0.7071] for every support. The straight version 2 hexapod's pairs mirror each other half a cycle apart to within 1 cm.

## Phase 7 follow-up: turned trunks and authored supports

The reviewer approved a focused follow-up inside Phase 7. It makes the two retained deferral tests pass, keeps the straight control and the legacy capture, and records sliding attachments as unsupported. Nothing from Phase 8 is started.

### Locomotion planned in the trunk's heading

The walk solver plans travel and footprints along +Z in about thirty places. Rather than thread a heading through all of them, a trunk that faces another way is baked on a copy of the asset turned about the vertical axis to face +Z. Every rotation key is conjugated, every translation and travel sample is turned, and root motion, the exported metadata and the audit use the heading (`heading` in degrees from +Z toward +X). The copy is used only when the recipe's layout, turned back, equals the asset's layout joint for joint; the mesh, bones and contacts are turned with it. Otherwise the clip is baked as before and the plan keeps a `motion.trunkHeading` warning with the reason.

**The retained test** (`paired_legs_clear_symmetrically_on_a_turned_trunk`). The hexapod is migrated to version 2 and its stations turned 45°. `trot` is the clip that engages the swing clearance on this rig (`maxSwingShift` 0.1025 on both). Each pair's left leg at time t is compared in its mount bone's frame with the right leg half a cycle later:

| Pair | Straight control | 45° trunk, planned in its heading | 45° trunk before the heading was planned |
| --- | --- | --- | --- |
| fore | 0.0076 | 0.0140 | 0.227 |
| middle | 0.0146 | 0.0101 | 0.204 |
| hind | 0.0081 | 0.0002 | 0.352 |

Units are metres. The last column was measured once at `4a8e21a` with the turn-back disabled, for this comparison; it is not a test and was not repeated after the foot-direction change below. Two different things separate the turned trunk from the straight one, and the test bounds them apart.

*The heading.* `heading_bake_is_an_exact_rotation_of_the_straight_clip` assembles one straight hexapod, turns that same asset 45° (the same voxels, with bones and contacts rotated and the layout rebuilt from the turned recipe), and bakes `trot` on both. Every rotation key of the turned clip equals the straight key turned about the vertical axis, and every translation key equals the straight key turned. The largest difference over every key of every track is 5.96e-8, float rounding. Travel along the heading is checked separately (`turned_trunk_travels_along_its_heading`, below). The heading cannot account for more than that.

*The mesh.* A turned recipe voxelises differently, so the heel and toe the mesh yields move a little. Heel and toe were also picked along world +Z, which on a turned foot is not along the foot (at 90° the heel-to-toe line was across it). They are now picked along the foot's own facing direction (`foot_heading` in `gb-rig/src/asset.rs`), and turned back they differ from the straight asset's by at most 0.023 asset units at both angles, about the straight mesh's own left/right voxel asymmetry (hind left heel at x 0.093 against right 0.114, voxel 0.016). Before this fix the same comparison gave 0.059 at 45° and 0.103 at 90°, measured once with a probe that is not kept.

The retained test compares the GLBs per phase. For each pair, at each of 32 phases, the left support and the right support half a cycle later are read in the frame the pair's mount bone carries, then compared with the straight trunk's at the same phase. The worst single-phase difference over the cycle, with the phase and side it falls at:

| Pair | 45° trunk | 90° trunk |
| --- | --- | --- |
| fore | 0.0152 (phase 28/32, left) | 0.0076 (phase 20/32, left) |
| middle | 0.0050 (phase 13/32, right) | 0.0068 (phase 13/32, right) |
| hind | 0.0090 (phase 3/32, left) | 0.0080 (phase 20/32, left) |

The test bounds every one of these at 2 cm, which is the order of the straight mesh's own left/right voxel asymmetry, not a derived tolerance. A difference that moved around the cycle would show here; a comparison of maxima could hide it. Before the foot-direction fix the same measurement gave up to 0.024 m at 45° and 0.017 m at 90°. An earlier draft compared against a straight trunk moved by a fraction of a voxel, as a noise floor. That control is invalid: the voxel grid is anchored to the geometry's bounds, so the shifted creature produced the same voxels (differences of 1e-8) and the floor was zero. It was removed rather than tuned.

*The baseline.* The straight control is itself 1.5 cm asymmetric on the middle pair (fore 0.0076, middle 0.0146, hind 0.0081), where issue 58 asks for an absolute 1 cm per pair. That asymmetry is the solver's sequential clearance, not the heading, and it is not claimed fixed. The test bounds all three trunks under 2 cm and requires the same clearance shift to 1e-3. Disposition: the absolute 1 cm bound on the clearance solver is deferred (roadmap, Phase 7 follow-up). It is not a Phase 8 requirement unless a benchmark brief needs mirror-symmetric clearance, in which case the benchmark reports the pair asymmetry it measures.

**Reconciling the earlier numbers.** The reviewer measured 0.22669 m on the fore pair at `048c0a6`; the earlier evidence said 2–8 cm. Both are right, for different clips. The 2–8 cm figures came from `walk_fwd_left` in `clearance_outward_follows_the_mount_frame` (fore 0.033, middle 0.022, hind 0.079 m, then 0.045, 0.044 and 0.041 m when that test last ran). That clip turns, so its pairs are asymmetric by design, and the test only reported them. The ignored test used `trot`, the clip that engages the clearance, and gave 0.2267, 0.2036 and 0.3524 m before the heading was planned (the table's last column). The first column of that table matches the reviewer's 0.22669 to four digits. All numbers use one metric, `pair_asymmetry` in `motion_v7.rs`, in metres, the exported GLB's units, not recipe units. For each pair it takes the left support's socket in the frame its mount bone carries, at 32 times over one cycle, and the right support's socket half a cycle later, in the same frame. The report is the largest distance between the two. Poses are read from the reimported GLB's animation, so they include the baked clearance, not the plan.

**Travel** (`turned_trunk_travels_along_its_heading`). On the same trunk, in place and with `--root-motion`, the audit has no findings and measures the declared speed.

| `trot` on the 45° trunk | In place | Root motion |
| --- | --- | --- |
| audit findings | none | none |
| measured speed, declared 0.476 m/s | 0.471 | 0.476 |
| worst planted drift (slip tolerance 0.0139 m) | 0.0016 | 0.0016 |
| root travel per cycle | 0 | 0.2598 m, along (sin 45°, cos 45°) to 1e-3 |

**World-frame control** (`world_frame_mounts_keep_the_heading_warning`). A turned trunk whose mounts keep `mount.frame` `world` cannot be turned without moving its legs. The plan keeps `motion.trunkHeading` as a warning ("this trunk cannot be turned to face it: bone fore_lower …"), the clip builds as before and exports no heading. The walk solver still crabs there. A clip that scales a bone unevenly also falls back, because that scale does not turn with the bones.

### Authored supports

A branch of `skeleton.joints` whose tip joint has both a `heel` and a `toe` contact, with at least two joints in the chain, is a support with its tip's name as the key. It joins the alternating groups and `gait.groups`, its inner hinge limits bound the solver, and the export gets `socket_KEY` and `contact_KEY_heel` and `_toe`. A hinge on the chain's first joint is not enforced, and the game-LOD foot-contact recheck covers generated legs only. A contact without both ends stays a reported point.

**The fixture changed.** The retained test's prop was one hinged segment from the pelvis to a foot 0.6 below it, with the patch about 0.1 above the generated feet. One segment can swing about its hip but cannot hold a point on the ground while the body moves, so it was never a leg. The prop now has a hip, a knee (hinge 0 to 110°) and a foot, with the sole at the generated feet's height. The test's assertions and the names `prop`, `prop_foot`, `heel`, `toe`, `prop_foot_L` and `prop_foot_R` are unchanged.

**The retained test** (`authored_contact_patch_plants_in_a_support_group`). Both feet are named in the two gait groups. The audit of the serialized GLB is clean, and measures the patch at four markers (see below):

| Support | Markers | Worst planted drift |
| --- | --- | --- |
| `prop_foot_L` | heel, toe, outer, inner | 0.00005 m |
| `prop_foot_R` | heel, toe, outer, inner | 0.00005 m |
| `fore_L`, `hind_R` (generated) | heel and toe | 0.00118 m, 0.00174 m |

The slip tolerance is 0.0139 m. The test also checks that the knee stays within its authored limits and moves more than 5° over the cycle. With no groups named, `trot` alternates the authored pair with the generated ones and the audit is clean. On a trunk turned 45° (`authored_support_plants_on_a_turned_trunk`) the audit has no findings and the prop's drift is 0.00005 m and 0.00006 m.

**A patch with width** (`authored_contact_patch_has_width_and_every_marker_plants`). A first version of the fixture had heel and toe both at x = 0, so its 4 cm line had no area and the audit could not see a roll about it. The prop's foot now declares four points: heel and toe 4 cm apart along the foot, `outer` and `inner` 6 cm apart across it. Every authored point except `sole` is exported as `contact_KEY_NAME` (names of letters and digits, one word), the audit reads all of them when heel and toe exist, and reports each one's worst drift in `markerDrift`. `supportRadius` is the farthest declared point from the sole, not half the heel-to-toe line. The test reads the serialized GLB:

| Check | `prop_foot_L` | `prop_foot_R` |
| --- | --- | --- |
| rest patch, length by width | 0.01929 long (heel to toe) by 0.02893 wide (outer to inner) m, area 0.00028 m2 (the polygon heel, outer, toe, inner) | same |
| worst drift of heel, toe, outer, inner | 0.00005 m each (slip tolerance 0.0139) | 0.00005 m each |
| lowest marker through the stance interior, from the footdown and footup events in the clip's metadata | on the floor, 0.0000 m | 0.0000 m |
| patch off flat (edge against edge, heel against toe) through the stance | 0.0011 m (tolerance 0.0069) | 0.0011 m |

The patch sizes are in the GLB's metres. A roll about the heel-to-toe axis would lift one edge, and a pitch would lift the heel or the toe; both would show as a difference between those pairs. This is a check of the planted pose, not a pressure or friction solver, and nothing here models load.

**Plan** (`authored_contact_patches_are_supports_and_lone_points_are_reported`). `authoredContacts` lists `prop_foot` with its contacts, `support: true` and `supports: ["prop_foot_L", "prop_foot_R"]`; the chain is `prop_L`, `prop_knee_L`, `prop_foot_L`, and lists `heel`, `sole`, `toe`, `outer`, `inner`. A `whisker` joint with one `tip` contact is `support: false`, with the reason.

### Disposition of the carryovers

| Item | Status | Limit on claims |
| --- | --- | --- |
| Gait and clearance in the trunk's heading (Phase 2 carryover) | Done for version 2 trunks whose mounts follow the trunk frame | World-frame mounts and clips with uneven bone scale still crab and warn |
| Contact patches on authored joints in support groups (Phase 3 carryover) | Done for branches of two or more joints with a heel and a toe | Typed plants and gait groups see them as supports. Every declared point is audited; the solver plants heel, sole and toe only, and no load or friction is modelled. The first joint's hinge limit is not enforced. The game-LOD foot recheck skips them |
| Bounded sliding attachments (Phase 4 carryover) | Unsupported | A slide needs an auxiliary bone and a rest-pose limit in the export. The acceptance test is retained in the roadmap: a part bound to a slide range reaches both limits in a reimported clip and stays seated on every game LOD. Phase 9 may verify this; the Phase 8 cat's sliding-shoulder requirement is reported blocked, not passing |

Typed plants remain checks of the baked pose, not a solver. A frozen brief that needs an unsupported feature is kept unchanged and the requirement is reported blocked.

## Three.js playback of the serialized GLBs

`motion samples` records the engine sampler's skinned vertices and markers on every LOD. `rust/tools/three_motion_parity.mjs` loads the same file with `GLTFLoader` and plays it with an `AnimationMixer`. For all five clips on all three LODs, in place and with root motion:

| Measure | Result |
| --- | --- |
| Largest error | 8.7e-7 m (tolerance 1e-4) |
| Sample counts per clip | keys 65–181, midpoints 64–180, plants and releases 2–6, plus both wrap frames |
| Continuous repeat | Each loop plays with `LoopRepeat` through one real repeat and is sampled before the seam, after it and before the second seam. Error against the engine's first cycle at the same clip time: 8.5e-7 m or less on every clip |
| Cycle delta | The root translation track's last key minus its first: 0 in place and for `idle`, otherwise the root travel below |
| Loop seam, in place | 0: every vertex closes to the start |
| Loop seam, root motion | 1.7e-8 m or less: every vertex at the end equals the start plus the cycle delta, so travel is added once (`seamTravel` equals the delta) |
| Broken loop controls | An in-place `stride_short` with one bone's last key turned 30° fails with a 0.157 m seam. A root-motion `stride_short` whose pelvis also carries the root's travel fails with a 0.145 m seam, and its seam travel is 0.2893 m, twice the 0.1447 m delta. The untouched `stride_long` in each file passes. The run exits 1 |
| Root travel per cycle | `stride_short` 0.1447 m, `stride_long` 0.2652 m, `trot` 0.2585 m and `walk` 0.3966 m: the strides the audit measures |

The showcase gate's existing `three_playback.mjs` (keys and midpoints) is unchanged and still passes.

## Baseline, not a gate: one motion edit to a baked preview

Changing `stride_long` from 0.55 to 0.45 and rebuilding that clip at one LOD took:

| Step | Time |
| --- | --- |
| Build | 8.74 s |
| `inspect` preview | 0.21 s |
| Audit | 0.66 s |

The audit then measured 0.4431 recipe units per cycle, and the build was clean. This is one run on this container and sets no limit.

## Not done in this phase

- **Corrective shapes and auxiliary bones** are reported as unsupported, not implemented. Weight paint, diffusion and twist distribution are the only repairs.
- **Protected seam locks.** Secondary motion locks the bones typed ops write or name, and planted effectors keep their plants (planted error 1e-16). Protected seams are not yet a lock target.
- **Distinct audit categories.** The audit has no separate categories for slow support, dynamic recovery, intentional shell overlap or self-collision. Inter-limb penetration appears only as the correction residual.
- **Untested gait shapes.** No test exercises a one-chain gait. An aerial gait is checked in the plan only; none is baked or played back.
- **Typed contacts do not hold a foot.** They are checks against the baked pose. A foot the base clip does not plant is refused, not corrected.
- **Sliding attachments** are not supported. Turned trunks with world-frame mounts, and authored supports' first-joint limits and game-LOD foot recheck, are also outside the claims above.
- **Targeted diagnosis only.** Unfiltered, the same fixture ranks a different fault first.
- **The legacy six-leg middle limb** still sinks in the phase 1 capture. The hexapod works around it rather than fixing the generator leg.
