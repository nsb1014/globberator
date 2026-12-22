# Phase 3 acceptance: skeleton authoring, branching limbs and constraints

Evidence for [phase 3 of the construction roadmap](../construction-roadmap.md#phase-3)
and its row of the [integration slice](../construction-roadmap.md#integration-slice).
Every check runs from a repository checkout with Cargo. No CI or packaging
is involved. The format is described in [joint trees](../../rust/docs/skeleton.md).

```sh
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-core -p gb-rig
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --test skeleton_v3 --test rig_controls --test legacy_controls --test spine_v2
cargo build --manifest-path rust/Cargo.toml --locked --release -p gb-cli
rust/tools/phase3_evidence.sh rust/target/release/globberator work/phase3-evidence
```

Recipe units are metres. Resolver positions are compared to 1e-5 and
positions decoded from float32 GLB matrices to 1e-4. Assembly grounds the
creature by one common vertical offset, reported with each case. Exported
binds stay translation-only: the script checks that every inverse bind
matrix has an identity rotation block.

## Integration slice

The phase 2 swimmer in version 2 (blank template, station `mid` with bone
`bend`, the `describe --examples` sail on `mid`, an authored `swim`) gains a
mirrored fin: `fin` hangs from `bend`, binds to station `mid`, and splits
through `fin_mid` into two tips, `fin_a` and `fin_b`. The joints are
declared child first. The probe moves `mid` by `x: 0.35`.

| Check | Case | Result |
| --- | --- | --- |
| Station move | Control against `mid.x = 0.35` | `bend` moves `[0.35, -1.3e-5, 0]` (the grounding shift changes by 1.3e-5). Every fin joint keeps its coordinates in the `mid` frame within 4.7e-8: for example `fin_a_L` at `[0.346732, -0.115244, 0.05]` in both. In world space the left tips move `[0.363443, 0.053762, 0]` and the right tips `[0.371422, -0.051136, 0]`: the station's translation and its turn, applied once |
| Local mirror | Right fin joints against the left | Within 1.25e-7 of the reflection across the `mid` frame's lateral axis `[0.988493, 0.151266, 0]`. The nearest world-X mirror is 0.044 away on the bent trunk. On the straight control the lateral axis is +X and the two coincide |
| Exported binds | Decoded GLB inverse binds against `rig resolve` | Agree within 1.0e-8 (control) and 2.65e-8 (offset) over all 15 bones |
| Exported parents | Decoded GLB node hierarchy | `fin_L`/`fin_R` under `bend`, `fin_mid_*` under its side's `fin`, both tips under its side's `fin_mid` |
| Playback, both tips | Every one of the 31 `swim` keys, reimported | All eight fin joints ride `bend` rigidly (within 7.7e-9 of their rest offset in `bend`'s animated frame). Each tip pair stays opposite across `bend`'s animated lateral axis within 1.5e-8. `bend` turns by up to 0.204 and every tip travels 0.13 to 0.15 |
| Clips | Reimported GLB | `["swim"]` for control, offset and the unfinned control. Khronos validator: 0 errors, 0 warnings |
| Non-quadruped control | The unfinned swimmer with the same station move | The 7 generated bones are bone for bone the finned swimmer's, and their parents are unchanged. The only difference is the sail's volume pivot, the centroid of its voxels, which moves 2.6e-6 because the fins widen the voxel grid |

The script leaves its exports in `WORK_DIR`, not in the repository:
`glb_control/`, `glb_offset/` and `glb_plain/`, and the skeleton-only draft
in `inspect/limits.png`.

## Phase 3 exit tests

| Check | Case | Result |
| --- | --- | --- |
| Reparent | `reparent` `fin_b` from `fin_mid` to `fin`, default `keep: "world"` | Preview lists the change and its reach (descendants `fin_b_L`, `fin_b_R`; no tracks or constraints). After the write every joint keeps its world rest exactly (0 over 14 joints); `fin_b.at` becomes `[0.22, 0, -0.06]`. The sail's voxel-centroid pivot moves 1.9e-6 because the clay changes |
| Reparent with frames | Rotated parent and asymmetric hinge, reparented with the default `keep: "world"` | World rest and authoring axes preserved. The two baked limit poses, reimported, put child and tip on the resolver trajectories (`reparented_hinge_keeps_frames_and_bakes_the_same_limit_poses`) |
| Mirrored asymmetric limit | `arm_tip` hinge `[-15, 40]` about `(0, 0.3, 1)` on a mirrored, rotated, station-bound arm | `rig reach` poses both sides at `min` and `max`. `arm_end_R` is the local mirror of `arm_end_L` within 1.2e-7 at both extremes; the extremes differ (0.021 against 0.055 from rest). The baked poses reimport as mirror images (`mirrored_asymmetric_hinge_poses_mirror_images_at_both_extremes`) |
| Unreachable target | Tail chain with a swing root and two hinges, target 2.8 beyond reach | Finite pose, `reachable: false`, `converged: false`, residual 2.80 after 9 iterations, active limits `tail0` cone and twist minimum and `tail1` max. Every joint stays inside its limit |
| Cyclic edit | Cycle written into the recipe; `reparent` of `fin` under its own tip | `rig.cycle` at `/skeleton/joints/0/parent` and `/skeleton/joints/3/parent`. Nothing written |
| Orphaned clip | `removeJoint` `fin_mid` while a clip keys `bone:fin_mid_L.rotation` | Preview `applicable: false` with `rig.orphanTrack` at the track's pointer. With `--out` the write is refused and no file appears. With an explicit `remap` the track moves and the clip bakes; a remap onto an occupied track or pivot fails with `rig.remapCollision` unless `replace` is set |
| Old rigs | Quadruped, native core, moth, ray and a version 1 swimmer | `rig_controls` pins their bones, parents, clips and bind transforms at `8ddfcfd` and passes unchanged, as do `legacy_controls` and `spine_v2` |

## Deferrals carried from phase 2

| Item | Result |
| --- | --- |
| Strict nested fields | A version 2 typo fails with `recipe.unknownField` at its full pointer and writes nothing. The covered blocks are a limb, mount, tip or part, blob params, native limb params, library tip and part params, prims part and tip params and their shapes, paw params, or a joint constraint. Examples: `/parts/0/mount/depht`, `/limbs/0/tip/params/lenght`, `/parts/4/params/shapes/0/radus`, `/skeleton/joints/0/constraint/refrence`. Recognised controls on each path still load. Version 1 keeps its outcome: library and prims params already refused unknown keys and now give the same pointer; the other blocks load with `recipe.ignoredField` at that pointer. `body.params`, `motion`, `skin`, `anatomy`, `expectations`, `rig` and the inside of a control's own value are not inventoried; the roadmap tracks them for phase 9 item 1. Every template, showcase and `describe --examples` recipe migrates and validates strictly |
| Local frames for library tips, children and capability frames | On the bent trunk a library tip (`hand_pincer` on a grasping arm), a library part (`hinged_gill_cover`), a child on that paired part (`eye_simple` `on` the gill), a child `onLimb` the arm and a prims flap all sit at the local mirror across their mount's lateral axis, exactly (1e-7). The tip's hinge frame and the gill's capability frame are local reflections, the flap's capability axes turn with its mount, and assembly passes `rig.reflection` against each pair's recorded mirror normal (`library_tips_children_and_capability_frames_mirror_locally`) |

## Review fixes after `f832eed`

| Finding | Fix | Check |
| --- | --- | --- |
| Paired socket radius changed version 1 | The left-measured radius is reused for the right tip only in version 2. Version 1 measures each side, as before. Its socket radius comes from the analytic clay, so its sides already agreed: the control below is identical at `5af4a80`, `f832eed` and now | `rig_controls` `version_1_paired_library_tips_keep_their_fit_and_geometry`: a version 1 quadruped with socket-sized `foot_hoof` tips. It pins, from `5af4a80`, the fitted tip scale, every bind, and per side the exported vertices skinned to each tip (count, centroid and bounds, 1e-6) |
| Nested params gaps | One inventory (`gb-rig/src/params.rs`) runs before layout. See "Strict nested fields" above | `version_2_rejects_unknown_nested_fields_at_their_pointer` covers 12 cases, each with a version 1 outcome and a known-valid control |
| A world-preserving reparent could move the right side | Every world-preserving edit compares both sides of every surviving joint before and after. A joint that would move more than 1e-6, turn its axes or disappear fails the edit with `rig.restMoved`, unless the op opts in with `allowMove: true`, which reports `moved` | `reparent_of_a_mirrored_tree_keeps_both_sides_or_refuses`. Bent trunk, `chest` → `pelvis`: refused, nothing written. With `allowMove`, only `wing_R` and `wing_tip_R` move (1.6 units, across the tilted pelvis midplane). Moving a joint out of its mirrored tree is refused. Straight trunk, same move: both sides keep position and axes (5.6e-13) |
| Deformation declarations were not live references | The orphan check, `remap` and the preview's `reach` cover `/expectations/deformations/*/bone` | `removing_a_joint_named_by_a_deformation_needs_a_remap`: without a remap, `rig.orphanBinding` at the pointer and no file. With `remap`, the bone follows and the recipe passes `check` |

## Review fixes after `23db526`

| Finding | Fix | Check |
| --- | --- | --- |
| The rest check laid out the candidate before the remap ran, so a part following a removed joint failed with `rig.unknownParent` even with a valid remap | `topology::apply` applies the explicit remap first, then lays out the candidate and checks both sides' rest. The caller writes nothing if either step fails | `removing_a_joint_a_part_follows_applies_the_remap_first`. It fails on `23db526` with the reported error. Removing `fin_mid` under a part that follows `fin_L`, `fin_mid_L`, `fin_a_L`: without a remap, `rig.unknownParent` at `/parts/1/params/joints/1` and no file. With `{"fin_mid_L": "fin_b_L"}`, the joints become `fin_L`, `fin_b_L`, `fin_a_L`, nothing moves, and the written recipe builds with those bones skinned |
| `reachable` only ruled out targets beyond the summed bone lengths, so a target closer than the hinge can fold read `reachable: true` | `reachable` is `true` only when proven (`solved`, or `withinRange` for an exact range with a free root), `false` when proven out of range (`beyondReach` or `insideFold`), and `null` when inconclusive. Each solve reports `distance` and `reachRange` (exact with one moving joint between root and end, otherwise the general link bound). The old check is now `withinSpan` | `reach_solves_within_limits_and_bounds_unreachable_targets`. The near crest target is `reachable: false`, `insideFold`, `withinSpan: true` for both solvers. Its exact range minimum equals the shorter limit fold within 1e-9, and the residual equals that minimum less the distance. A swept hinge matches the exact range within 1e-4. The far target is `beyondReach`, the reachable ones `solved`, and the tail solve with one iteration is inconclusive (`null`). Through the CLI on the arm: near distance 0.020 against range [0.169, 0.181], residual 0.149 |

## Phase 3 items

| Item | Delivered | Not yet |
| --- | --- | --- |
| 1. Joint tree | `skeleton.joints` with stable IDs, parent (authored or generated), `at`, `rotate`, `station`, `name`; parent order independent of declaration; several top-level branches under `root`; `mirror` and `repeat`. Rejects cycles, duplicate names after mirroring, invalid axes, missing parents and stations | |
| 2. Unified chains | `rig resolve` reports one joints view of generated and authored joints with owner, source pointer and frame. A `prims` part follows authored or generated joints with `params.joints`. A joint that redefines a generated bone fails with `rig.contradiction`. References move by ID through `remap` | |
| 3. Topology edits | `insertJoint`, `branch`, `splitJoint`, `reparent`, `detachJoint`, `mirrorJoint`, `removeJoint`, revision-checked with a preview of descendants, tracks, constraints, weights, skin and attachments. World rest kept by default; explicit, collision-checked remaps | |
| 4. Joints and reach | `fixed`, `hinge` (with `reference`) and `swing` constraints in joint frames, mirrored with their side. `rig reach`: angle poses, closed-form two-link with pole, bounded damped least squares, dependency order with `rig.cycle` and `rig.contradiction`, residual, active limits and convergence. Existing limb `bendLimits` are read as hinges | |
| 5. Appendages | Each authored branch has its own offsets, local frame, optional `radius` clay, `socket` and `role` labels and point `contacts`; unpaired, mirrored and repeated chains share one interface | Swept section profiles along a branch and an authored girdle (phase 4 item 2). Sockets on authored joints that `attach` and `swapTip` can target (phase 4 item 1). Contact patches with area (phase 7 item 1) |
| 6. Round trip | `rig inspect` writes `limits.png`, a skeleton-only draft with joint axes, hinge arcs and swing cones, and lists every limit. Baked clips export as ordinary transforms; binds, parents and attachments verified after reimport. Constraints stay in the recipe; `rig.json` `runtime` says what a GLB reproduces (names, parents, translation-only binds, weights, baked clips) and what it does not (frames, limits, stations, contacts, mirror and repeat rules) | |
