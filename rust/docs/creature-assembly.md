# Assemble and inspect a creature

Run from the repository root. Rust resolves the recipe, builds the skinned
mesh and exports the game GLB. The CLI and MCP use the same commands. For a
new animal, [choose the body and joint layout](designing-a-creature.md)
before fitting tips.

## Try a change on both sides

```sh
python3 pf.py rust rig resolve walker.json > original.json
rev=$(python3 -c 'import json; print(json.load(open("original.json"))["revision"])')
python3 pf.py rust rig resolve walker.json --limb fore --tip hoof --revision "$rev" --out hoof.json
python3 pf.py rust motion plan hoof.json --clips walk
python3 pf.py rust check hoof.json --out game
```

Omit `--out` to preview. Both sides rebuild from a single UID. A changed
recipe or engine invalidates the revision. Resolve it again before editing.
The destination must be new. An unknown tip fails without creating a recipe.
Review removed bones, fitted contacts and the rebuilt clips. A missing mesh
sample is reported as unavailable.

`--tip` also takes a JSON file with [your own shapes](tips-and-hinges.md).
For MCP use `rig` with `{"action":"resolve","recipe":"walker.json"}`,
then repeat with `limb`, `tip` and the returned `revision`. Pass `out` to
save. See [topology edits](topology-edits.md) to add a pair, replace the body
or repair stale tracks in one preview. Use [adaptive walking](motion-controls.md#preview-an-adaptive-walk)
to compare new support schedules after each edit.

## Choose a body and limbs

An axial recipe uses a spine and optional `spine_body` or `profile_body`.
For a star, jelly or disc, omit the spine and use `radial_body`. You write its
shapes, and it finds a socket at the end of each arm.

```json
{"format":"globberator3js.recipe","name":"star",
 "body":{"part":"radial_body","params":{"arms":5,"shapes":[
   {"type":"ellipsoid","center":[0,0,0],"radii":[0.16,0.09,0.16]},
   {"type":"cone","a":[0,0,0],"b":[0,0,0.36],"r":[0.08,0.035]},
   {"type":"cone","a":[0,0,0],"b":[0.342,0,0.111],"r":[0.08,0.035]},
   {"type":"cone","a":[0,0,0],"b":[0.212,0,-0.291],"r":[0.08,0.035]},
   {"type":"cone","a":[0,0,0],"b":[-0.212,0,-0.291],"r":[0.08,0.035]},
   {"type":"cone","a":[0,0,0],"b":[-0.342,0,0.111],"r":[0.08,0.035]}]}},
 "motion":{"locomotion":"crawl","include":["idle","crawl"]}}
```

- `arms` is 2 to 64, evenly spaced. Arm 0 faces forward. With two arms they
  face left and right.
- Sockets and bones are `arm_0`, `arm_1` and so on. `armName` renames them.
- `rigid: true` keeps the body on one bone.
- `motion.locomotion` picks the action: `pulse`, `crawl` or `paddling` (`swim`).

Use `describe RECIPE` for positions and owners. Set `mount.socket` on an
attached limb or part. Use `mirror:false` for a single site. Body actions
carry attached chains with their supports. Axial gait tools require a spine.

Limbs are joint chains: `segments`, `radii` and an optional
[tip](tips-and-hinges.md). An explicit `tip:null` removes the tip.

## Seat a part on the surface

Add `orient` to a `prims` part to stand it on the clay. Its y axis then grows
out of the surface.

| `orient` | Its z axis |
| --- | --- |
| `surface` | Along the body |
| `face` | Kept up |
| `forward` | Out of the surface |
| `native` | The mount's own axes |
| `flush` | Along the body, following the real slope of the clay |

`inset` sinks it by a depth in recipe units. `describe --examples` has a horn,
an ear and a hinged jaw to start from.

## Inspect movement

Set `motion.wholeBody` to true for support-driven transfer on a walk with
at least three legs. Keep speed and framing fixed when comparing to the
original. [Watch the comparison](../../docs/creature-evidence/walk.mp4).
Set `motion.trunkFlexibility` to `"flexible"` when the walk should flex.
`motion plan --strict` rejects unconsumed clip fields.

```sh
python3 pf.py rust inspect hoof.json --glb game/creature.glb --clips walk --video --out review
```

Use the GLB path printed by check. Review the event plot and both views.
The gold marker is the vertex centroid, a rough visual proxy for mass that
depends on mesh density. Mint marks scheduled foot sockets. Omitting
`--glb` uses dense recipe inspection for collisions and deformation.

The five existing delivery gates still block. Look in `gates.behavior` in
the report for sampled joint travel, acceleration, torso excursion and
velocity closure. Sampling aims at 60 Hz with 8 to 3600 intervals. Frame
numbers are zero based. Multiply by intervalSeconds to get playback time.
Velocity changes over four times the interior mean and a declared flexible
trunk with virtually constant end-to-end vector are review cues. No new
physical or style threshold is calibrated as a delivery gate.

## Review how a part sits in its host (pilot)

```sh
globberator mount review RECIPE UID[,UID...] --out DIR [--plane x=0.0] [--voxel V]
```

For each part UID the review reads the built clay's region tags and reports
two groups of numbers that do not depend on each other:

- `seating`: whether the part is a separate shell (`surface: independent`),
  the fraction of its surface area inside the host's shell
  (`seatedAreaFraction`) and outside it (`exposedAreaFraction`), and
  `depth`, the deepest seated vertex's distance to the host surface in clay
  units. A fused part (`surface: joined`, the default) has no separate shell
  to cut, so the report says `separateShell: false` and lists
  `seamTriangles` and no depth.
- `tip`: the seat point, the tip point, the tip direction, the host normal at
  the seat, and the angle from that normal, the elevation above the ground
  plane and the splay from the body midplane, in degrees.

It also writes `section_PLANE.png`, a cross-section through the seat: host
outline in grey, the part inside the host in blue and the exposed part in
orange. On a seated part, `inset` moves the shell in or out and changes
`seating`; `params.pitch` turns it and changes `tip`. Change one,
rerun the review and compare. The tip angle is measured against the normal
of the nearest host vertex, which is rough on a fused part, so treat the tip
numbers of a `joined` part as approximate. This command is a pilot: it
reads the clay as built and does not validate a mount.

## Check the physical mount after an edit

Use `changedAttachments` in an edit preview to identify existing instances
whose host, socket, parent, seating frame or direct mesh supports changed.
A seated child's `attachment.point` is the contact site before root
inset. The layout records recipe coordinates. Exported rig metadata uses
grounded metres. The normal and tangent describe the placement axes.
A paired child on an unpaired offset part seats on opposite sides of that
same part. Check both fit records for a missing surface along a mount
normal. The probe samples the selected host's additive clay and may fall
back to the authored point on a thin shell.

`directSkinSupports` names the bones used by direct mesh weights. A wing
membrane can depend on several supports even though each joint has one
transform parent. Use the GLB playback boundary measurements to locate
high-strain regions after baking. The graph omits weights generated later
by clay fusion and painting.
