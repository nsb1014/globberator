# Phase 4 acceptance: volumes, individual parts and surface connections

Evidence for [phase 4 of the construction roadmap](../construction-roadmap.md#phase-4)
and its row of the [integration slice](../construction-roadmap.md#integration-slice).
Every check runs from a repository checkout with Cargo. No CI or packaging
is involved. The formats are described in
[volumes, membranes and anchors](../../rust/docs/volumes-and-membranes.md),
[trunk frames](../../rust/docs/trunk-frames.md#closed-section-contours),
[connections and weight transfer](../../rust/docs/rig-controls.md) and
[local components](../../rust/docs/presets.md#local-components).

```sh
cargo test --manifest-path rust/Cargo.toml --locked --release --workspace
cargo build --manifest-path rust/Cargo.toml --locked --release -p gb-cli
rust/tools/phase4_evidence.sh rust/target/release/globberator work/phase4-evidence
```

The script runs the 25 phase 4 tests with their scratch directories inside
`WORK_DIR`, so every GLB and report the tests assert on stays there. It then
decodes those exports with the Python standard library and prints the
values below. It also renders the reimported membrane slice and runs the
full catalog audit. Nothing it writes is committed. Recipe units are metres
(`metersPerUnit` 1) and the clay voxel is 0.016. Every game export has three
LODs. The membrane slice uses 3000, 1200 and 500 triangles. The other cases
use 4000, 1600 and 700, because at 500 triangles the generic piece gate
already finds a detached sliver on the larger slice.

## Integration slice

The phase 3 swimmer (version 2, bent trunk, sail, mirrored fin tree bound
to `mid` and splitting into `fin_a` and `fin_b`) gains a tip joint on each
branch, a hinge on each branch, and a mirrored `web` membrane. The web
spans rail A (`fin_mid` +0.012, `fin_a`, `fin_a_tip`) and rail B (`fin_mid`
-0.012, `fin_b`, `fin_b_tip`), 0.006 thick with 0.01 edges. A one-shot
`spread` clip keyed through `rig reach` folds the branches by 22° at 0.5 s and
extends them at 1.0 s, inside the hinge limits. The `swim` clip is kept.

The table measures the reimported, skinned web on every game LOD, posed
by the decoded node transforms. "Anchor to web" is the largest distance
from any of the four branch anchors to the nearest web vertex. "Anchor to
fin" is the same distance to the fin's clay. "Web to tip midpoint" is the
distance from the midpoint of the two tips to the posed web surface.

| LOD | Web vertices (L/R) | Pose | Tip gap | Anchor to web | Anchor to fin (L/R) | Web to tip midpoint (L/R) |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | 70 / 73 | rest | 0.1800 | 0.0050 | 0.0142 / 0.0120 | 0 / 0 |
| 0 | | fold | 0.1150 | 0.0050 | 0.0141 / 0.0120 | 0.0145 / 0.0143 |
| 0 | | extend | 0.2349 | 0.0050 | 0.0141 / 0.0120 | 0.0030 / 0.0030 |
| 0 | | swim 0.45 s | 0.1800 | 0.0050 | 0.0142 / 0.0120 | 0 / 0 |
| 1 | 37 / 38 | rest | 0.1800 | 0.0050 | 0.0152 / 0.0160 | 0 / 0 |
| 1 | | fold | 0.1150 | 0.0050 | 0.0149 / 0.0158 | 0 / 0 |
| 1 | | extend | 0.2349 | 0.0050 | 0.0149 / 0.0158 | 0 / 0 |
| 1 | | swim 0.45 s | 0.1800 | 0.0050 | 0.0152 / 0.0160 | 0 / 0 |
| 2 | 30 / 28 | rest | 0.1800 | 0.0050 | 0.0198 / 0.0188 | 0 / 0 |
| 2 | | fold | 0.1150 | 0.0050 | 0.0196 / 0.0185 | 0 / 0 |
| 2 | | extend | 0.2349 | 0.0050 | 0.0196 / 0.0185 | 0 / 0 |
| 2 | | swim 0.45 s | 0.1800 | 0.0050 | 0.0198 / 0.0188 | 0 / 0 |

The web stays on its anchors in every pose on every LOD. The 0.0050 is
half the edge thickness, so each anchor sits inside the sheet. The anchors
stay inside the fin's clay, within the test's bound of the joint radius plus
one voxel (0.024 to 0.028). Folding closes the tip gap by 0.065 and extending
opens it by 0.055, and the web still spans it. Both sides agree. The pose
report samples `swim` 45 times and `spread` 61 times per side, with no fault.
The largest root gap, from each anchor moved with its bone to its rail on
the exported sheet, is 0.00015 (L) and 0.00025 (R). The allowance,
`rootGapTolerance`, is 0.008: the larger of half a voxel and half the
thickness (0.003). The clip list after reimport is `["swim", "spread"]`. The
script writes `renders/lod{0,1,2}/`: top views of each reimported LOD every
0.25 s through `spread`, folded at 0.5 s and extended at 1.0 s.

## Phase 4 exit tests

| Check | Case | Result |
| --- | --- | --- |
| Lean and heavy trunks | The finned swimmer, then with a branch profile, a girdle and a fusiform `belly` volume (region `paunch`) | Same 15 bones. Grounding shift 0. Every bind is identical (0) except the sail's voxel-centroid pivot, which moves 3e-5. `paunch`, `finray_L/R` and `girdle_L/R` are export regions (`lean_and_heavy_trunks_share_their_joint_transforms`) |
| Swap a tip on one pair | `rig resolve --limb claw --tip hand_basic` on the slice swimmer's claw pair, seated on the fin trees' `claw` sockets and declared `weld` | The candidate keeps the mount and `connect`. 26 bones outside the claw keep their binds exactly and their `swim` keys (1e-6 at every fifth key); the claw loses its two jaw bones. On LOD0 the body, both barbels, the plate, the sail and both webs keep every vertex (0 distance) and every weight by bone name. On LOD1 and LOD2 the largest move is 0.0049 (`barbel_a`, LOD1) and 0.0219 (body, LOD2), against the larger of one voxel and that LOD's own simplification error (0.0310 and 0.0715 for the body). The host fins, more than three voxels from either claw, move at most 0.0044, 0.0052 and 0.0107. Every connection row keeps its result (`swapping_a_tip_on_one_pair_leaves_neighbouring_limbs_unchanged`) |
| Crossed membrane rails | The two rails' tip anchors swapped | `membrane.crossedRails` at `/parts/1/params/rails`, `web_L`. Nothing written |
| Sheet pulled off its anchors | Paint moves the web's rail bones (`fin_mid`, `fin_a`, `fin_b` and both tips) to `bend`, under `spread` at 22° | Intact at rest. Both webs fail with `membrane.rootGap` 0.0335 at `/parts/1/params/rails/1/2`, `spread` 0.5 s, against 0.008. The control peaks at 0.00015 (L) and 0.00025 (R) (`a_sheet_pulled_off_its_anchors_fails_on_its_root_gap`) |
| Overfolded sheet | `spread` keyed past the hinge range | Both webs fail with `membrane.invertedFace` at column 9, row 4, `spread` 0.233 s. Each grid cell's two exported triangles are checked separately; a unit test flips one triangle of a cell whose quad still faces forward (`a_single_flipped_triangle_is_an_inverted_face`) |
| Detached tip | The claw's `offset` set to `[0, 0.12, 0]`, in its socket joint's axes | `claw_L` and `claw_R` fail with `attachment.detached` at `/parts/2/connect` on LOD0, LOD1 and LOD2. The right offset mirrors the left across the local lateral axis within 1e-4 |
| Free limb fused to its neighbour | `barbel_b` moved to `u` 0.36, beside `barbel_a`, which declares `clear` from it | Only `barbel_a` fails, with `attachment.fused` at `/limbs/0/connect/1`, on all three LODs |
| Lifted plate | The independent `plate` (`overlap`) lifted by `offset` `[0, 0.06, 0]` | `plate` fails with `attachment.detached` at `/parts/3/connect` during `swim` on all three LODs. The generic detached-geometry gate finds no detached piece on LOD0, which is why connections are checked by region |
| Torn weld | `barbel_b`'s bones repainted to `chest` | Still shares triangles at rest. `barbel_b` fails with `attachment.seamStretch` at `/limbs/1/connect` during `swim` on all three LODs (relative stretch 5.27, compression 0.12). The base peaks at 2.57 and 0.48 |
| Catalog audit | `catalog audit --seed 55`, all 328 families | 328 implemented (269 surface, 40 tip, 15 limb, 4 core), 3,882 geometry cases, 483 placements, 19 native exports through the Khronos validator, 11 refused tip/socket pairs (`socket.incompatible`). Attachment: 324 verified, 4 inapplicable. Compared row by row with the same command at the phase 3 handoff `d97c9fd`, no family changes. The only difference is the fit record's new `socket` field, which is `null` for every library mount |

## Connections on the base slice

Per connection, by LOD (4000, 1600 and 700 triangles):

| Connection | Mode | Result per LOD |
| --- | --- | --- |
| `barbel_a` → body | weld | 32, 30 and 26 shared triangles; seam tear range [0.92, 1.07], [0.92, 1.08], [0.92, 1.07] |
| `barbel_a` → `barbel_b` | clear | 0 shared; closest 0.1626 in `swim` on every LOD |
| `barbel_b` → body | weld | 32, 26 and 25 shared; seam tear range up to [0.48, 1.89], [0.48, 2.09], [0.67, 2.57] |
| `claw_L`, `claw_R` → `fin_L`, `fin_R` | weld (socket) | 17 and 21 shared on every LOD; seam tear range [0.72, 1.48] and [0.58, 1.61] |
| `plate` → body | overlap | Furthest 0.0002, 0.0016 and 0.0035 against a 0.016 tolerance |
| `sail` → body | implied weld | 25, 19 and 13 shared; reported, not gated |
| `web_L`, `web_R` | seam (rails) | Root gap 0.00013 and 0.00015 against 0.008; checked by the membranes gate |

## Weight transfer

With the barbels crowded together (`u` 0.30 and 0.36), proximity skinning
reports 65 `barbel_a` vertices taking up to 0.472 of their weight from
`barbel_b` (mean 0.141), and 71 the other way (up to 0.496). With
`skin.transfer: "connected"` and diffusion on, the same influence is
reported with `pruned: true`. The largest `barbel_b` weight on any
`barbel_a` vertex falls from 0.472 to 0 on LOD0 and LOD1. On the uncrowded
slice both modes give identical weights on every LOD and report nothing
lost. `beyondRoot` lists one appendage, the sail: 62 body vertices carry up
to 0.454 of its weight past its join's root. The webs are not listed,
because they hang from the fins (`transfer_v4`).

## Deferrals carried from phase 3

| Item | Result |
| --- | --- |
| Swept section profiles along an authored branch, and an authored girdle | A mirrored `finray` volume (three joint anchors, sampled width and depth, an upward bulge) and a fusiform `girdle` from station `mid` to the fin root. Each right side matches the left reflected across the bent trunk's lateral axis `[0.988493, 0.151266, 0]`, within 3.0e-10 over 108 probes (`finray`) and 2.8e-13 over 54 (`girdle`). Moving `mid` from x 0.35 to 0.45 moves `fin_L` 0.0999 and `fin_R` 0.0997, and each volume's field follows in its fin's frame within 1.7e-9 (`branch_profiles_and_girdles_mirror_locally_and_follow_a_station_move`) |
| Sockets on authored joints that `attach`, `swapTip` and search can target | `attach --socket hand` seats a library pincer on `fin_a_tip`, parented to each side's joint within 0.02, and the right side is the local mirror within 1e-6. `swapTip` accepts `hand_basic` and refuses `bat_hindfoot` with `socket.incompatible` at `/parts/1/part`. A world-keeping reparent of `fin_a` keeps the claw and the branch at rest (1e-5), and the preview names `hand_L` on `fin_a_tip_L` and `hand_R` on `fin_a_tip_R`. An unknown label fails with `socket.unknown` at the mount (`authored_sockets_take_attach_and_swap_and_keep_rest_through_reparent`) |
| Socket frame through a reparent of its own joint | `fin_a_tip`, which carries the `hand` socket with `facing` `[0.08, 0, 0.03]`, reparented onto `fin_b` with world rest kept. `fin_b` is off the line from `fin_a` (the directions differ) | On each side the joint's position and axes, the socket's point and normal, the claw's bone and its clay field over 125 probes are unchanged (largest 2.1e-17). The normal is the joint's `facing` in its own axes, x mirrored on the right. With the old normal, taken from the parent to the joint, the socket turned from `[0.918, -0.183, 0.351]` to `[0.487, -0.097, 0.868]` (`authored_sockets_take_attach_and_swap_and_keep_rest_through_reparent`) |
| Socket class on every entry path | A `bat_hindfoot` on the `hand` socket through `attach --socket hand`, and as an authored mount | Both fail with `socket.incompatible` at `/parts/1/part`, as `swapTip` does, and nothing is written. A label that names no class (`grip`) takes the same foot |
| Volume anchors in topology edits | A mirrored `brace` volume: `{"surface": "body", "from": {"joint": "fin_b"}}`, `fin_mid`, `fin_b` | `removeJoint fin_b` without a remap fails with `rig.unknownAnchor` at `/parts/3/params/anchors/0/from/joint`, and nothing is written. With a remap onto `fin_a`, both forms are rewritten and the result builds. A `keep: local` reparent of `fin_b` lists the brace's anchors 0 and 2 in `displacedAnchors` (0.0371 and 0.1118 on the left, 0.0260 and 0.1118 on the right), and the finray none. `reach.attachments.anchored` lists the brace. A world-keeping reparent displaces nothing (`volume_anchors_follow_remaps_and_report_displacement`) |
| Closed custom section contours (from phase 2) | A six-point keeled contour at `mid`: its points and edge midpoints lie within 0.00012 of the built surface. Over 200 samples along the trunk, the seam stays on +lateral, the winding never flips and the angle never folds back. The same polygon from another start point, wound the other way, builds the identical GLB. A bowtie fails with `spine.selfCrossingContour`. Two points, a non-numeric point and a contour that misses the curve each fail with `recipe.invalidContour` at their pointer, and nothing is written. Squared sections build no contour loft. Version 1 ignores `contour` with a warning, and its GLB is identical to the control's (`volumes_v4`). Mounts and `surface` follow the contour: the edge midpoint (0.11, 0.12) reports depth 1.000000 at theta 47.49°, and remounts within 1.5e-7. Five other points on both sides round-trip within 1e-5. Depth-1 mounts at eight angles on each side lie within 0.0031 of the loft (a quarter voxel is 0.004). The normal on edge (0.16, 0)–(0.06, 0.24) is that edge's within 1e-6, and a `prims` part mounted there seats on the loft. A trunk without contours keeps the section mapping exactly (`contour_mounts_and_surface_queries_follow_the_contour`) |

## Phase 4 items

| Item | Delivered | Tests |
| --- | --- | --- |
| 1 · Anchor contract | Joint, station, socket and surface anchors, with local `at` and explicit `side`. They resolve against bones before meshing; a surface anchor resolves against a named preceding surface. Loops are refused, and an ambiguous paired name fails with `rig.ambiguousAnchor`. Previews list `displacedAnchors` of membranes and volumes after a host edit; `removeJoint` needs a remap for a joint that a rail or volume anchor names, directly or through `from`. A socket on an authored joint takes its frame from the joint (`facing`), and its class rule holds on every entry path. Support bones are kept separate from skin weights | `membrane_v4` (faults, socket, anchor edit) |
| 2 · Broad masses | `volume` parts: swept or fusiform along two or more anchors, sampled width and depth, taper, bulges, blend, order, region, tone, subtract and caps. A section under the voxel warns with `volume.belowResolution` | `volumes_v4` |
| 3 · Membranes | `membrane` parts: two anchor rails, a patch grid, thickness and edge support, billow, mid-span support, and rail weights normalised across the patch. A separate mesh. Crossed rails, inverted faces (either exported triangle of a cell) and collapsed spans are refused at rest and reported with clip, time and cell when posed. A root gap beyond `rootGapTolerance` fails with `membrane.rootGap`, naming the anchor, clip and time | `membrane_v4` |
| 4 · Attachments | `connect` on limbs and parts: `weld`, `overlap` and `clear`, with targets and a `gap`. The checks run on every exported LOD through `_REGION`, with seam stretch for welds, and a blocking `connections` gate. Weld seams and small regions are locked through simplification. Renames follow; removals of a named target are refused | `attachments_v4` |
| 5 · Local components | `preset derive` of a joint subtree with its dependent parts. Named inputs with units, ranges and targets; requirements with remappable joint and station IDs; copies under a new root. `preset sample` records a tested range and comparison renders. `preset search` matches shape, function, socket and fit. `describe --capabilities` covers all 328 families with no gaps | `components_v4` |
| 6 · Weight transfer | `skin.transfer: "connected"` limits the initial solve and diffusion to connected regions. Explicit paint still runs last, and weights are normalised after pruning. `skinTransfer` reports lost influence and shared skin past each join's root. Seams are checked after posing and on every LOD | `transfer_v4`, `attachments_v4` |

Deferred to later phases: bounded sliding attachments (phase 7 item 4) and
a soft outer envelope as its own operation (phase 5 item 3). See the
roadmap's [phase 4 deferrals](../construction-roadmap.md#phase-4).

## Correction after acceptance

Writing phase 5's mirrored sculpt frames exposed a phase 4 mirror fault,
fixed on the phase 5 branch. An anchor's local `at` was reflected on the
right side only in socket and core frames. On an authored joint the right
side took the left offset unreflected, because the joint's right axes
already carry the reflection in `x`. So a lateral offset landed on the
wrong side of the right joint. A socket on an authored joint also took
world up for its `y` axis, where it now takes the joint's own up.

`paired_anchors_with_lateral_offsets_mirror_locally` mirrors a web's rails
and a volume with a joint anchor `at [0.02, 0.01, 0.012]` and a socket
anchor `at [0.01, 0.004, 0.003]`. Before the fix the right web's first rail
anchor was 0.04 from the reflected left one, and the socket anchor
1.29e-3. After it, all 8 anchors mirror within 2.2e-16.

Re-measured with `rust/tools/phase4_evidence.sh` (26 tests):

| LOD | Web vertices (L/R) | Pose | Tip gap | Anchor to web | Anchor to fin (L/R) | Web to tip midpoint (L/R) |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | 70 / 70 | rest | 0.1800 | 0.0050 | 0.0142 / 0.0120 | 0 / 0 |
| 0 | | fold | 0.1150 | 0.0050 | 0.0141 / 0.0120 | 0.0145 / 0.0145 |
| 0 | | extend | 0.2349 | 0.0050 | 0.0141 / 0.0120 | 0.0030 / 0.0030 |
| 1 | 37 / 36 | rest | 0.1800 | 0.0050 | 0.0152 / 0.0160 | 0 / 0 |
| 2 | 30 / 28 | rest | 0.1800 | 0.0050 | 0.0152 / 0.0188 | 0 / 0 |

The webs now match on LOD0. The remaining L/R difference in "anchor to
fin" comes from sampling the fin's clay, not from the anchors, and was
there before. Root gaps are 0.000145 on both sides.

Two tests needed changes, and neither was weakened:

- **Clearance against a reduced LOD.** On LOD2, `barbel_a`'s `clear`
  check against `barbel_b` reported 0.0127, while the barbels' vertices
  were 0.176 apart. The nearest "target" triangle was a body sliver
  (regions body, body, `barbel_b`; edges 0.166, 0.164 and 0.014). It
  counted because one corner was on `barbel_b`. The check now takes as
  faces only triangles that lie wholly on the target. In a triangle shared
  with a third region, it counts just the target's corners. The closest
  approach is now 0.1714 on every LOD, and the crowded `barbel_b` case
  still fails with `attachment.fused`.
- **Tip swap exit test.** LOD0 was a 4000-triangle reduction of the
  21000-triangle mesh, and reduction runs to a global budget. A different
  claw changes where the last collapses land, here on the rear body 0.37
  from either claw, so "LOD0 keeps every neighbour exactly" held by
  coincidence. LOD0's budget is now 40000, so LOD0 is the meshing output
  itself. Every neighbour, both webs included, keeps every vertex and
  weight exactly. LOD1 and LOD2 keep the bounded check: body 0.0045 and
  0.0265 against 0.0318 and 0.0623.
