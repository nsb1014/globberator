# Assemble and inspect a creature

Run from the repository root. Rust resolves the recipe, builds the skinned
mesh and exports the game GLB. The CLI and MCP use the same dispatcher.
This exercise edits a pawed rig to demonstrate socket fitting. Keep the
original recipe for comparison. For a new animal, [choose the body and
joint layout](designing-a-creature.md) before fitting tips.

## Find a host and try a paired change

```sh
python3 pf.py rust new --template quadruped --out walker.json
python3 pf.py rust search hoof --socket foot
python3 pf.py rust catalog audit --seed 55 > evidence.json
python3 pf.py rust describe --part foot_hoof --evidence evidence.json
python3 pf.py rust rig resolve walker.json > original.json
rev=$(python3 -c 'import json; print(json.load(open("original.json"))["revision"])')
python3 pf.py rust rig resolve walker.json --limb fore --tip foot_hoof --revision "$rev" --out hoof.json
python3 pf.py rust motion plan hoof.json --clips walk
python3 pf.py rust check hoof.json --out game
```

Omit `--out` to preview. Both sides rebuild from a single UID. A changed
recipe, engine or library lock invalidates the revision. Resolve it again
before editing. The destination must be new. Substituting `hand_pincer`
for the hoof should return `socket.incompatible` without creating a recipe.
Review removed bones, fitted contact evidence and the rebuilt clips. A
missing mesh sample is reported as unavailable.

For MCP use `rig` with `{"action":"resolve","recipe":"walker.json"}`,
then repeat with `limb`, `tip` and the returned `revision`. Pass `out` to
save. The `catalog` and `motion` tools take actions `audit` and `plan`.
Search accepts `socket` and `role`. Search and describe accept an `evidence`
path. With a current matrix, try `search hoof --socket foot --evidence
evidence.json --verified attachment`. Attachment checks use the requested
socket class. Default export evidence applies only to the recorded host.
See [topology edits](topology-edits.md) to add a pair, replace the core
or repair stale tracks in one preview. Use [adaptive walking](motion-controls.md#preview-an-adaptive-walk)
to compare new support schedules after each edit.
An outdated audit yields untested evidence. A verified default placement on
a proxy host says nothing about movement or the fit on your creature.

## Choose a body and limbs

An axial recipe uses a spine and optional `spine_body` or `profile_body`.
For a radial or continuous body omit the spine and its rig stations.
Example with a deforming rim and an idle clip included by default

```json
{"format":"globberator3js.recipe","name":"bell",
 "body":{"part":"bell_radial","params":{"lobes":8,"dome":0.45}},
 "motion":{"include":["idle","pulse"]}}
```

| Body part | Socket names | Action beyond idle |
| --- | --- | --- |
| bell_radial | rim_0 through lobes minus one | pulse |
| sea_star_rayed_core | ray_0 through ray_4 | crawl |
| urchin_test | plate_0 through plate_9 on one rigid core | none |
| ray_continuous_pectoral_disc | pectoral_0 and pectoral_1 | swim |

Use `describe RECIPE` for positions and owners. Set `mount.socket` on
an attached limb or catalog surface. Use `mirror:false` for a single site.
Core actions carry attached chains with their supports. Axial gait tools
require a spine.

Use `limbs[].generator` to select one of the 15 native families. Example
replacement for the template's first limb

```json
{"uid":"fore","role":"foreleg","generator":"leg_digitigrade",
 "mount":{"bind":["r4","r5",0.6],"theta":-27,"depth":0.8},
 "terminal":"paw","params":{"hock_lift":0.6}}
```

Keep the template's hind mount for rear legs. The foreleg variant has a
trailing elbow. The default paw uses procedural geometry. An explicit
`tip:null` removes the tip. Catalog feet use the fitted mesh by default
except the point-contact tarsal hook, which uses anatomical landmarks.
A request for `tipMesh` fails if there are too few dominant vertices.
The original `chain` generator still accepts authored geometry and family hints.
Native flight wings and swim flippers infer locomotion when the recipe does
not specify it. Review the actual clips with `rig resolve`.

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
orange. The `inset` control (in root radii) moves a seated shell in or out
and changes `seating`; `rot` turns the part and changes `tip`. Change one,
rerun the review and compare. The tip angle is measured against the normal
of the nearest host vertex, which is rough on a fused part, so treat the tip
numbers of a `joined` part as approximate. This command is a pilot: it
reads the clay as built and does not validate a mount.

## Check the physical mount after an edit

Use `changedAttachments` in an edit preview to identify existing instances
whose host, socket, parent, seating frame or direct mesh supports changed.
A catalog child's `attachment.point` is the contact site before root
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
