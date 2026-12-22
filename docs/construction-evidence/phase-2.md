# Phase 2 acceptance: three-dimensional spines and section profiles

Evidence for [phase 2 of the construction roadmap](../construction-roadmap.md#phase-2)
and its row of the [integration slice](../construction-roadmap.md#integration-slice).
Every check runs from a repository checkout with Cargo. No CI or packaging
is involved. The format is described in [trunk frames](../../rust/docs/trunk-frames.md).

```sh
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-core
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --test spine_v2 --test legacy_controls --test blank_default
cargo build --manifest-path rust/Cargo.toml --locked --release -p gb-cli
rust/tools/phase2_evidence.sh rust/target/release/globberator work/phase2-evidence
```

Recipe units are metres. Resolver positions are compared to 1e-5 and
positions decoded from float32 GLB matrices to 1e-4. Assembly grounds the
creature by shifting every bone by one common vertical offset, so bind
deltas are reported both raw and with that shift removed.

## Integration slice

The swimmer is the blank template with station `mid` (bone `bend`)
between `r0` and `r1`, the `describe --examples` sail mounted on `mid`
at `theta` 90, and an authored `swim`. The probe moves `mid` by
`x: 0.35`.

| Check | Case | Result |
| --- | --- | --- |
| Version 1 control | The swimmer as version 1 with `x`, `roll`, `left`, `ventral` and `exponent` on `mid` | `recipe.ignoredField` warnings at `/spine/1/x`, `/spine/1/roll`, `/spine/1/left`, `/spine/1/ventral` and `/spine/1/exponent`. Decoded top view equal to the control's, GLB byte-identical (`sha256 978d51c0170d01a5`) |
| Explicit migration | `migrate --to 2` on the swimmer with `mid.x = 0.35` | Writes a new file. `applied` lists `/spine/1/x` (station `mid`, 0.35). `pinned` lists the sail (mount frame turned 8.7°), which gets `"frame": "world"`. `moved` lists `bend` by `[0.35, 0, 0]` and the sail joints by `[0.345916, -0.000311, 0]` |
| Idempotent | Migrating the result again | `unchanged: true`, byte-identical file |
| Planar trunk | Migrating the stock swimmer without `x` | Empty `applied`, `pinned` and `moved`. Resolver rest equal to version 1 |
| Station-bound joint | Version 2 control against `mid.x = 0.35` | `bend` world bind position moves `[0.35, 0.000167, 0]` in the resolver and the decoded GLB. Removing the grounding shift (−0.350923 control, −0.350755 offset) leaves `[0.35, 0, 0]` within 1e-5. GLB and resolver agree within 2.6e-8 |
| Transported frame | Frame at `mid` | Lateral `[0.988493, 0.151266, 0]`, up `[-0.151266, 0.988493, 0]`. Matches an independent projection-method frame within 1e-5 |
| Attached points | Sail mount and descendant joints | Mount `[0.345916, 0.656689, 0]`, equal to the point the translated and rotated frame gives for `theta` 90, `depth` 0.15. `sail_1` and `sail_end` sit at the chain turned into that frame, within 3.2e-8. `sail` itself is re-pivoted into its clay by assembly, as in version 1, and is held to one voxel (0.016) |
| Top view | Decoded top-view mask | 4851 trunk pixels change. The midline sag measure goes from −0.5 px (control) to 36.8 px (offset) |
| Clips | Reimported GLB | `["swim"]` for both builds. Khronos validator: 0 errors, 0 warnings |

The script leaves its renders and exports in `WORK_DIR`, not in the
repository: the decoded top views in `top_v2_control/top.png` and
`top_v2_offset/top.png`, the GLBs in `glb_v2_control/` and
`glb_v2_offset/`, and the spine sheet in `inspect/spine.png`.

## Phase 2 exit tests

| Check | Case | Result |
| --- | --- | --- |
| Shapes | Straight, vertical section, sideways S-bend, rolled asymmetric body, tight turn | All validate and build. The S-bend and tight turn carry `spine.foldover` warnings below the error threshold |
| Continuity | S-bend through its inflection | Up stays `+Y` and the lateral axis has no jump between samples (unit test `sideways_s_bend_keeps_up_vertical_through_the_inflection`) |
| Folded profile | Section wider than the bend radius | `spine.foldover` error naming station `c`. No output |
| Reversal | Chord turning back over 150° | `spine.reversal` at `/spine/1`, station `b`, with a suggested intermediate point. No output |
| Strict fields | Unknown top-level or station field, non-finite value, zero radius, exponent outside 1–16, duplicate ID | Each rejected with a JSON Pointer. No output |
| Base radius under extents | `w: 0` with valid `left`/`right`, and `h: -0.1` with valid `dorsal`/`ventral` | `recipe.invalidField` at `/spine/1/w` and `/spine/1/h`. No output. Version 1 is unchanged: it doesn't read extents, and the explicit zero-radius fixture still loads |
| Surface inverse | Straight equal-radius exponent-4 section, the 45° depth-1 mount at normalised (0.840896, 0.840896) | `surface` returns `theta` 45, `depth` 1. Exponent-2 control: `theta` 45, `depth` 1. The old ellipse inverse returned 47.5° and 1.1846 on the bent probe below |
| Surface round trip | Limb pair on the bent `mid`, rolled 12°, `left` 0.16, `right` 0.22, `dorsal` 0.2, `ventral` 0.12, exponent 4. Exponent-2 control | For each side, `surface` at the mount point returns that side, `theta` 50 and `depth` 1. Rebuilding the pair from the answer puts the mount on the queried point and the resolved root joints on the original's, within 1e-5 |
| Mount normals | Superellipse sections | Library part seating and the reported `frames` normals use the superellipse gradient, perpendicular to the boundary within 1e-6. Ellipse and version 1 normals are unchanged |
| Paired library part | `ear_pinna` pair on the bent `mid` | Mount points and normals are exact mirrors across the local lateral axis. The seated right ear holds that mirror within 1.3e-4 and is 0.666 from the world-X mirror. Both sides hang from `bend`. `surface` inverts the right point to `theta` 40, `depth` 1 |
| Paired limb edit | `rig edit --mirror` on a chain limb on the bent `mid` | Construct and pivot modes move `fin_1_L` by the world delta and `fin_1_R` by its reflection across the mount's lateral axis, within 1e-5 |
| Legacy fixtures | Version 1 fixtures, including the one carrying an ignored `x` | `legacy_controls` and `blank_default` pass unchanged: bind transforms, spans and clips as pinned in phase 1 |
| Showcases | Migrating the quadruped template and the beagle, moth and ray | All migrate. Largest mount move: quadruped 8.3 mm, beagle 13.6 mm, moth 5.9 mm, ray 0. The quadruped pins `fore` (15.1°), `hind` (2.7°), `tail` (4.9°) and `head` (57.0°) |
| Inspection | `rig inspect` on the bent swimmer | `spine.png` shows centreline, station IDs, local axes, section rings and mount normals. The report carries `frames` by station ID and arc fraction |
| Regression | `cargo test --workspace --locked --release` at `c6d3013` | 194 passed, 0 failed, 1 ignored (phase 1: 175; first phase 2 handoff at `38a651d`: 191). The evidence script exits 0 on the same commit |

## Behaviour changes

- `"version": 2` is accepted. Version 1 recipes load, build and warn as in
  phase 1.
- Version 2 stations take `x`, `roll` (degrees), `left`, `right`, `dorsal`,
  `ventral` and `exponent`. Validation is strict at the top level and in
  stations.
- New `migrate RECIPE --to 2 --out NEW.json` command, also exposed over
  MCP. It refuses to overwrite a file.
- Spine-mounted limbs and procedural parts on a bent version 2 trunk turn
  with the mount frame. `"frame": "world"` in the mount keeps version 1
  orientation.
- On a version 2 trunk, the right instance of a spine library pair is
  seated at the local mirror, and both sides of a pair take the trunk bone
  at their mount's position along the curve.
- `describe RECIPE` and `rig inspect` report `frames`. `rig inspect`
  writes `spine.png`.
- `surface` reports sides as `left (+lateral)` and `right (-lateral, ...)`
  on a version 2 trunk.
- `rig edit` and `rig fit` move station `x` in version 2. `rig edit` on a
  turned limb writes the world delta back into the mount frame and mirrors
  it across the local lateral axis.

## World-X inventory

From `grep -rnE "RIGHTV|\[-(x|p\[0\]|v\[0\])|fn (mirrored|reflected|canonical)|x \* side|\* side," rust/crates`
at the Phase 2 commit, with each hit classified.

**Fixed in phase 2**

| Site | Change |
| --- | --- |
| `gb-core/src/recipe.rs` `Spine::frame_at`, `mount_point`, `project` | Dispatch to the transported frame for version 2 |
| `gb-parts/src/body.rs` `spine_body` | Version 2 lofts sections in the transported frame |
| `gb-rig/src/layout.rs` limbs and procedural parts | Built locally, then turned by `Turn` (`[lateral, up, tangent]`) |
| `gb-rig/src/layout.rs` library pairs | `local_pair` seats the right instance at the local mirror |
| `gb-rig/src/layout.rs` `mount_bone` | Bind arc instead of projection, so both sides share a bone |
| `gb-motion/src/anim/rig.rs` limb side | Unsuffixed limb side from the frame lateral |
| `gb-tools/src/ops.rs` `surface_point` | Transported lateral and per-side extents |
| `gb-tools/src/rig_edit.rs` construct and pivot mirror | Mount frame and local reflection for turned limbs |
| `gb-tools/src/rig_fit.rs` | Keeps the lateral residual in version 2 |

**Correct as is**

| Site | Why |
| --- | --- |
| `gb-rig/src/layout.rs:138` `Turn::offset`, `gb-parts/src/limb.rs:24`, `blob.rs:9`, `prims.rs:105` | Side sign applied in the authored (local) frame before the turn |
| `gb-rig/src/layout.rs:376` limb shape chain | Joints taken back to the local frame before `prims` rebuilds them |
| `gb-rig/src/layout.rs:737`, `:750` | `onLimb` and core-socket offsets: not spine mounts |
| `gb-parts/src/body.rs:100` `profile_body` | Traced profile path, preserved. It owns a side-view outline in the YZ plane and does not read station `x`, `roll` or extents |
| `gb-tools/src/behavior.rs:90` | Quaternion sign, not a side |
| `gb-motion/src/anim/m3.rs` `RIGHTV` in body-level pitch and roll | Rotations about the body's own axis at the root, not a side |

**Remaining, with owning phase**

| Site | Assumption | Owner |
| --- | --- | --- |
| `gb-rig/src/layout.rs:614–615` `canonical`/`reflected` for `on` and `onLimb` children | A child's handedness mirrors world X | Phase 3 item 5 (per-branch frames) |
| `gb-parts/src/library.rs:199`, `:240` | Library tip parts and their capability frame mirror world X | Phase 3 item 5 |
| `gb-rig/src/invariants.rs:33` `reflected` | Tip hinge frames compared as world-X mirrors | Phase 3 item 5 |
| `gb-motion/src/anim/rig.rs:313`, `:387` | Tip frames mirror world X, and a `prims` part's motion frame is `I3`, so motion sees a turned part in world axes | Phase 3 item 5 |
| `gb-motion/src/anim/{pose,solve,animator,fin_wave,clearance}.rs` `side * …` with `RIGHTV` | Limb strokes, outward and clearance directions use world X per side | Phase 7 (composable motion) |
| `gb-motion/src/quadruped.rs` ear splay | World-X side constants | Phase 7 |
| `gb-tools/src/rig_inspect.rs:338` | The joint sheet picks a bone's side view by `rest[0] < 0` | Phase 3. Pairing by `_L`/`_R` name (`rig_inspect.rs:186`, `rig_optimize.rs:116`) is correct as is |
| `gb-rig/src/paint.rs:87–88` | Paint regions `in`/`out` take the side from world X | Phase 5 |

## Deferred, not phase 2 scope

These are recorded with a destination and acceptance evidence in the
roadmap's [phase 2 deferrals](../construction-roadmap.md#phase-2):

- Closed custom section contours (item 3) move to phase 4 item 2. Sections
  are ellipses or per-quadrant superellipses. Rings of that form cannot
  self-cross, so the only crossing check is foldover between stations.
- Strict validation of fields nested in limbs, parts, mounts and params
  moves to phase 3 item 1.
- Library tips, `on`/`onLimb` children, tip hinge invariants and motion
  capability frames that mirror world X move to phase 3 item 5.
- Motion strokes, outward and clearance directions that use world X per
  side move to phase 7.

## Remaining gaps

- Parallel transport has no twist of its own. A bend that rises and turns
  at once carries a small twist, which `roll` corrects.
- Migration can move mounts on sloped showcases by up to 13.6 mm (beagle),
  because version 2 mounts follow the curve the body loft already used.
  `moved` reports each one.
- Assembly re-pivots a part's root joint into its clay, so the sail root
  is held to one voxel rather than 1e-5.
