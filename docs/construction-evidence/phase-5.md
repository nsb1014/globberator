# Phase 5 acceptance: reproducible local sculpting

Evidence for [phase 5 of the construction roadmap](../construction-roadmap.md#phase-5).
Every check runs from a repository checkout with Cargo. No CI or packaging
is involved. The format is described in [sculpting the clay](../../rust/docs/sculpting.md).

```sh
cargo test --manifest-path rust/Cargo.toml --locked --release --workspace
cargo build --manifest-path rust/Cargo.toml --locked --release -p gb-cli
rust/tools/phase5_evidence.sh rust/target/release/globberator work/phase5-evidence
```

The script runs the phase 5 tests with their scratch directories inside
`WORK_DIR`, so every GLB and report the tests assert on stays there. It then
decodes those exports with the Python standard library, prints the values
below and writes the preview sheets. Nothing it writes is committed. Recipe
units are metres and the clay voxel is 0.016. Every export has three LODs at
40000, 1600 and 700 triangles. LOD0 is unreduced, so a vertex compared there
is the field's own.

## The stack on the swimmer

The phase 4 swimmer slice (bent version 2 trunk, sail, mirrored fin tree
with its `web` membrane, two barbels, a claw pair and a plate) takes this
stack, with `protect: [{"membrane": "web"}]`:

| Op | Kind | Frame | Mask | Strength |
| --- | --- | --- | --- | --- |
| `ridge` | inflate | station `mid` | curve along the upper flank, r 0.008, falloff 0.016 | 0.012 |
| `groove` | deflate | station `mid` | curve along the lower flank, r 0.006 | 0.01 |
| `finsmooth` | smooth, pair | joint `fin_mid` | sphere r 0.035, 6 iterations | 1 |
| `orbit` | deflate, pair | station `r1` (head) | sphere r 0.018 | 0.014 |
| `scar` | inflate, one side | station `r1`, side L | three-point curve, r 0.004 | 0.006 |

Measured on the decoded rest mesh against an unsculpted build of the same
recipe. A vertex counts as moved beyond 0.05 voxel (0.0008):

- `ridge` moved 81 body vertices by up to 0.0115. `groove` moved 64 by up
  to 0.0060.
- `finsmooth_L` and `finsmooth_R` moved only their own fin (33 and 36
  vertices, up to 0.0053 and 0.0046).
- Protection: fin vertices within 0.012 of the web that moved, 0 with the
  web protected (largest 0.00001) against 75 without (largest 0.0065). The
  web's vertices on every LOD are identical to the baseline in both.
- The stack written through `apply` (`sculptAdd`, `sculptSet`,
  `sculptToggle`, `sculptMove`, `sculptRemove`) builds the same bytes as the
  stack written by hand.
- Every joint, centred pivots included, matches the unsculpted build.

Decoded per region, LOD0 vertices off every unsculpted position: body 983
of 11347, fin_L 206 of 515, fin_R 212 of 553, and 0 on the barbels, claws,
plate, sail and both webs. LOD1 and LOD2 are reduced again after the edit,
so a change anywhere on a surface moves vertices across it.

## Mask and transition band against the dense reference

`--sculpt dense` visits every cell of the grid. The default `bounded` mode
visits only each op's box.

| Build | GLB sha256 | Cells visited |
| --- | --- | --- |
| unsculpted | `f8095cfbdf2f` | 0 |
| bounded | `1270e2c19c95` | 2,670 |
| dense | `1270e2c19c95` | 2,202,928 |
| every op `enabled: false` | `f8095cfbdf2f` | 0 |
| `--sculpt off` | `f8095cfbdf2f` | 0 |

The bounded and dense builds are byte-identical. Disabling every op, or
building with the stack off, restores the baseline byte for byte. Of the
1,396 vertices the stack moves, 10 lie beyond every op's box and the
three-voxel transition band, by at most 5.7e-7. That is the mesh
smoothing's ripple, 1/1400 of the tolerance. Around the ridge, by zone:

| Zone | Vertices | Mean | Max |
| --- | --- | --- | --- |
| Mask core | 22 | 0.0085 | 0.0098 |
| Falloff | 13 | 0.0041 | 0.0050 |
| Band | 66 | 0.0003 | 0.0032 |
| Beyond | 30 | 0.0000 | 0.0000 |

`sculpt preview` writes a sheet per op (before, after, mask weight on the
unsculpted surface, and the op's own displacement) and the whole creature's
displacement from three views. Each op's displacement sits inside its mask
weight. Along the web rails the `finsmooth` mask weight is zero.

## Mirrored face and unilateral scar

- `orbit_L` moved 126 vertices, `orbit_R` 98. All of them are recessed
  below the unsculpted surface, by up to 0.0089 and 0.0100.
- Reflecting the core vertices across the head's local midplane puts them
  within 0.0078 of the other side. The pair resolves its frame per side on
  the bent trunk.
- `scar` moved 164 vertices, all on +lateral. None moved within its reach
  mirrored to the right.

## Tessellation change

The same stack at voxel 0.016 and 0.012 keeps each op on the same region,
with these centre shifts and depths:

| Op | Region | Centre shift | Depth 0.016 / 0.012 |
| --- | --- | --- | --- |
| ridge | body | 0.0012 | 0.0115 / 0.0119 |
| groove | body | 0.0028 | 0.0060 / 0.0078 |
| finsmooth_L | fin_L | 0.0023 | 0.0053 / 0.0027 |
| finsmooth_R | fin_R | 0.0028 | 0.0046 / 0.0028 |
| orbit_L | body | 0.0050 | 0.0089 / 0.0105 |
| orbit_R | body | 0.0044 | 0.0100 / 0.0101 |
| scar | body | 0.0027 | 0.0052 / 0.0056 |

## Repair: a deliberate seam fault

A deflate sphere (r 0.035, strength 0.05) at barbel_b's root cuts the
barbel off the body.

- `check` fails the `sculpt` and `connections` gates.
- The barbel's weld fails with `attachment.detachedPiece` on LOD0, LOD1 and
  LOD2 (111 loose vertices on LOD0). Each fault names `pinch`. The
  connection lists the op's pointer `/sculpt/ops/0` and the moved bounds of
  barbel_b (min [0.323, 0.397, -0.165], max [0.387, 0.483, -0.098]) and of
  the body.
- The sculpt gate reports `sculpt.topologyChanged` (pieces 7 → 8) and
  `sculpt.foldover`, each with bounds, the op and its pointer. Each also
  suggests `{"op": "sculptSet", "id": "pinch", "field": "strength", "value": 0.025}`.
  Half strength is not always enough, and the docs say to build again. At
  strength 0.01 every gate passes.
- In a run, `run accept` refuses the pinch candidate and lists its fault
  codes and pointers. `run reject` returns to the accepted baseline, and the
  gentle pinch is accepted as candidate 002.

An op that moves no surface gets a `sculpt.noEffect` warning (see
[the midpoint trial](#midpoint-trial)).

## Review follow-ups: empty masks, mirrored noise, removed surface, contacts, envelopes and seams

These are the negative controls from the second review of this phase. They
run in `sculpt_review_v5` and print with the evidence script.

- **Empty selection:** an inflate whose mask intersects two disjoint
  spheres builds as a no-op in both modes. The spheres sit at x −0.1 and
  +0.1 in the mid frame, with r 0.02 and falloff 0.01, at voxel 0.01. Both
  the bounded and the dense GLB match the build without the op
  (`396d91748f55`), and the gate warns `sculpt.noEffect`. Before the fix,
  the op's box had min above max. That box went through the unsigned cell
  arithmetic, and the stack switched the grid to its dense layout. Empty
  ops are now reported with `empty: true` and left out of the build.
  Joints that the unsculpted build supplies are now shifted exactly when
  the grounds agree. This moved the stack's digest above from
  `149868637b88` by the last bit of six joint translations. Every vertex
  measure is unchanged.
- **Paired noise:** noise samples in the op's local frame, and the right
  copy's x is reflected. On the symmetric blank trunk, with one seed and
  size 0.04 (five voxels), the right side's moved vertices mirror onto the
  left surface within 2.2e-4 (95th percentile). The unsculpted mesh's own
  asymmetry is 1.2e-4. Two seeds give 5.5e-3, and the pattern is 0.0043
  deep. At size 0.015 the residual is 1.1e-3, because sub-voxel patterns
  alias differently on each side of the lattice. The docs ask for a size
  above about four voxels.
- **Removed protected surface:** the unsculpted-to-sculpted pass now
  checks protection as well as leaks. As a control, 609 vertices in the
  web's protected zone are pushed into the clay until they leave the zone.
  The edited asset fails with `sculpt.protectedMoved` naming
  `/sculpt/ops/0`.
- **One lifted contact:** each named contact is compared on its own. On
  the quadruped migrated to version 2, a deflate under `fore_L.heel` lifts
  that contact from 0.0110 to 0.0082. Another contact holds the lowest
  point, so the ground shift stays 0.0347. `sculpt.contactChanged` names
  `fore_L.heel` with its rest position and height. Two of 12 contacts are
  reported.
- **Envelope beside other damage:** the repair builds the envelopes alone.
  It allows only the joins and merges that build shows, and lays any other
  topology or bridging change on the non-envelope ops. The crest envelope
  alone passes. With the barbel pinch added to the same stack, there is one
  `sculpt.topologyChanged` (pieces 7 → 8), naming `pinch` at
  `/sculpt/ops/1`.
- **Seam-only failure:** a deflate on the body under the independent plate
  passes the `sculpt` gate but fails `connections` (plate,
  `attachment.detached`). `run candidate` now stores the membranes, sculpt
  and connections gates under `seams`. `run accept` refuses the candidate
  ("fails its seam gates: connections (plate)"), and `run.json` keeps
  `accepted: "000"`.

No headless Three.js playback log exists for the before and after swimmer
exports. The playback check in this phase was the engine's own decode of
the exported GLBs above.

Schema faults fail at their pointer before anything is written:
`sculpt.unknownOp`, `sculpt.unsupportedStage`, `sculpt.unboundedMask`,
`sculpt.duplicateId`, `sculpt.unknownMembrane`, `sculpt.invalidMask`,
`sculpt.invalidFrame`, `sculpt.unknownRegion`, `sculpt.invalidGroup` and
`recipe.unknownField`. An unknown id in an edit fails with
`sculpt.unknownId` and lists the stack's ids.

## The phase 4 deferral: a soft outer envelope

Phase 4 moved "a soft outer envelope over a group of shapes" to this item.
An `envelope` op over a named group offsets its clay and relaxes it. On the
swimmer, a `crest` part of three ellipsoids along the back with gaps
between them was enveloped with an offset of 0.018:

- The crest's own triangles, welded by position, form 3, 3 and 0 pieces on
  LOD0, LOD1 and LOD2. LOD2 loses the region entirely. Enveloped, they form
  1, 1 and 1 pieces, so the surface is continuous and the region is listed
  on every LOD.
- All 35 joint transforms are unchanged (largest difference 0).
- The repair checks pass: 549 vertices moved, only on `body` and `crest`.

## Fine detail: the time-boxed checkpoint

Item 4 is reported separately and does not gate phase 6.

The spike applied a mesh-stage crease after meshing. Its depth followed a
Gaussian profile along a segment on the flank, keyed by rest position and
region so it replays on any tessellation. A fine crease 0.0032 wide (a
fifth of a voxel) and a broad one 0.032 wide ran at voxels 0.016, 0.012
and 0.008, then were reduced to the game LODs. The table gives the share
of the authored depth that the vertices carry along the crease, and the
deepest share kept on each LOD.

| Voxel | Crease | Along the crease, mean / min | Deepest kept on LOD0 / 1 / 2 |
| --- | --- | --- | --- |
| 0.016 | fine | 0.42 / 0.10 | 0.56 / 0.00 / 0.00 |
| 0.016 | broad | 0.99 / 0.98 | 0.84 / 0.65 / 0.65 |
| 0.012 | fine | 0.69 / 0.17 | 0.83 / 0.83 / 0.83 |
| 0.012 | broad | 1.00 / 0.98 | 0.76 / 0.76 / 0.34 |
| 0.008 | fine | 0.52 / 0.09 | 0.69 / 0.21 / 0.00 |
| 0.008 | broad | 0.99 / 0.98 | 0.98 / 0.70 / 0.69 |

Every edit kept its region, so the kill criterion as written passes. The
measurement shows what that criterion leaves out. Detail below a voxel
aliases: the depth carried along it varies by up to a factor of 10, and it
vanishes from reduced LODs depending on where the vertices fall, not on
the edit. Field-stage edits two or more voxels wide are carried and are
stable through retessellation (see the table above).

**Decision.** The roadmap's fallback applies to sub-voxel detail. It bakes
to a normal map or is sculpted after `handoff` in Blender, and it is
excluded from the release claim. `stage: "mesh"` stays refused with
`sculpt.unsupportedStage`, which names both routes. The engine claims
field-stage edits of two voxels and wider. The rule for when to bake is in
[sculpting.md](../../rust/docs/sculpting.md#fine-detail).

## When weights are sampled

Field operations run before meshing and never read skin weights. A `bone`
or `region` mask selects the primitives that bone or region owns at rest,
which stand in for the roadmap's dominant-weight filter. Skin weights are
computed afterward on the sculpted surface. The repair check
`sculpt.weightsEscaped` fails a build when an unmoved vertex outside every
op's reach changes its weights by more than 0.01. Joints, centred pivots
included, come from the unsculpted build, so a sculpt never moves the
skeleton.

## Other changes found on the way

- **Anchor mirroring:** authored-joint and socket anchors now mirror local
  offsets on the right. The phase 4 evidence was corrected.
- **Socket basis:** a joint socket now carries its resolved basis (`up`) on
  the shared socket list, and anchors and mounts both read it. A socket whose
  `facing` is its joint's up takes the joint's z across the normal.
  Previously anchors fell back to world up while mounts used the joint's z.
  The test is a tilted, mirrored fin tip with `facing: [0, 1, 0]` and an
  offset on every axis. Anchor and socket bases agree exactly, and the pair
  mirrors within 1.7e-16.
- **Clearance and overlap:** the target's surface is its own triangles,
  plus, from a triangle it shares with a third region, the edge between two
  target corners or a lone target corner. The phase 4 LOD2 sliver, with one
  target corner, stays excluded.
  - A unit control models the reduced-LOD case. An appendage point 0.05
    from a target edge's midpoint, and over 0.4 from both ends, measures
    0.05: it fails `clear` and is seated for `overlap`, which shares this
    distance. A point beside a one-corner sliver measures to the corner,
    not the sliver.
  - Scanning the swimmer's exported LODs found no case where such an edge
    is nearer an appendage than its ends by more than 0.008 (plate on
    LOD2, 0.17 away), so the control is synthetic.
- **Loose pieces:** weld connections report pieces cut off their own region
  (`attachment.detachedPiece`), welding by position across UV seams.
- **Geometry gate:** it measures loose pieces against the main piece's
  triangles, not its vertices. The old measure reported the plate detached
  on LOD2.

## Midpoint trial

A fresh agent was given a fictional brief, "the Thornlynx", a horned
mountain cat. It had only the public CLI and docs, no reference, Blender or
engine source. All assets stayed in a scratch directory outside the
repository and are separate from the frozen final holdouts. Nothing from
the trial is committed. The agent built a static model and an idle clip
that pass every gate. In plain clay it reads as a horned rabbit or rodent,
not a cat. I inspected the untextured views and close-ups, and they agree:

| Feature | What the tools gave | Workaround or manual sculpt |
| --- | --- | --- |
| Head | Round with a short muzzle. Eye sockets from two deflate spheres read as rings, not recesses. Cheek ruffs read as jowls. | A manual sculpt of brow and ruffs. No cat head part. |
| Paws | Stock digitigrade paws plant cleanly but are narrow. The pads are not visible. | Acceptable. Broad pads need a control or a sculpt. |
| Ears | The stock ear part crossed at the midline until a rotation found by trial splayed it. | Tufts failed twice (sideways at the base, floating). They need a tip socket on the ear, or Blender. |
| Horn roots | Eight rotation and control combinations of the stock swept horn all pointed forward, and the fit report still said in range. | Hand-built cones swept back but sit on top of the skull, look like sausages and have ragged tips. |
| Tail | Too short, its own sizing error. The stock tuft is dark and spiky, not blunt clay. | Tone override and a blunt tuft. |

Sculpt-specific findings, and what changed:

- A spine ridge whose curve sat inside the body moved nothing, and the gate
  passed silently. Fixed: `sculpt.noEffect` now warns and points at
  `surface`. The docs say that station `w` and `h` are half-extents.
- The agent did not find the candidate's repair result. It is in
  `run.json`, and the docs now say so.
- The agent reported `sculpt` as an unknown command. With the binary built
  from this branch, `sculpt list` and `sculpt preview` work, and `help`
  lists them. Not reproduced. The release binary was rebuilt while the
  trial ran, so the agent may have caught an older build.

Missing operations, in the trial's priority order, to weigh for later
phases:

1. A taper along a curve: the ridge looks like a uniform rod.
2. An op that grows tufts or spikes.
3. Predictable part rotation, or `backswept` and `splay` controls, with a
   direction check in the fit report.
4. Tip sockets on stock parts (ear tufts).
5. A cat head part.

Smaller items:

- The `apply` add syntax is undocumented, and a wrong key gives a
  misleading uid error.
- `describe --part` lists `u`, which mounts reject.
- `render part:UID` fails for parts mounted on other parts.
- Close-up framing.
- A neutral-tone override.
