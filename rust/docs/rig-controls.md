# Surface relationships and skin weights

Choose how each limb or part meets the rest of the creature. Put `surface`
beside the item's `uid`. This controls clay meshing and automatic skinning.
Bones keep their existing parents, so the same motion can drive each version.
If the skin tears or folds where a limb swings, set its [`skinSpread`](limb-shape.md#let-the-skin-follow-a-deep-swing).

| `surface` | When to use it | Result |
| --- | --- | --- |
| `joined` (default) | A limb growing from a joint | The usual root blend, limited by `rootReach` on a boned appendage. Intersecting shapes can still fuse farther along it. |
| `continuous` | A feature embedded along its length | Blend with the host throughout using the primitives' regular blend radii and weight falloff. The joint stays at its authored mount. |
| `independent` | A plate, ear or other piece that must move against its neighbour | Mesh a separate clay shell for each instance. Only primitives in that shell contribute automatic weights. |
| `separate` | A thing that is not part of the animal: a hermit crab's shell, a saddle, a held stick | As `independent`, with a bone of its own and its own mesh in the exported file. See [separate objects](#separate-objects). |

Tips and parts mounted via `on` or `onLimb` inherit the host's shell. Give a
child `surface` set to `independent` to start another shell. Subtractive shapes
affect only their shell. Existing direct meshes keep their own connectivity.

Independent shells can intersect at their seats. They still share one skeleton
and export as disconnected regions of the skinned mesh. A part without a bone
continues to follow its host. Give it a bone or chain to animate it separately.
Seat each shell against the body, check for visible gaps at full extension and
inspect each LOD. The detached geometry gate still applies. The build report
lists shell names and dense mesh counts in `independentSurfaces`.

## Sweep a shape along a line

A `sweep` is one round tube along a smooth line. Use it for a horn, a tusk, a
tentacle, a spiral shell or a raised ridge, in place of a string of cones.

```json
{"type": "sweep", "path": [[0,0,0], [0,0.1,0.02], [0,0.15,0.1]], "r": [0.03, 0.004], "ridges": {"count": 9, "height": 0.15}}
{"type": "sweep", "coil": {"turns": 2.9, "radius": 0.165, "shrink": 0.52, "rise": 0.1}, "r": 0.125}
```

- `path` passes through every point. `r` is one radius, `[start, end]`, or one for each point.
- `coil` starts at the shape's `center` heading along z, and curls up toward y. `shrink` is
  the size of each turn next to the one before, and `r` shrinks with it. `rise` is how far
  the first turn climbs along x; a negative one climbs the other way, for a coil of the
  other hand. Turn it with `pitch`, `yaw` and `roll`.
- A shorter coil is the start of a longer one. To hollow a shell, add the same coil
  with fewer `turns`, a smaller `r` and `"subtract": true`.
  With `[start, end]`, a taper runs over the turns given, so give the shorter coil the
  radius the longer one has where it stops.
- `ridges` are rings around the tube. `height` is a share of the radius.
- On a part with a `chain`, a sweep bends smoothly with the bones, as other shapes do.

## Keep only where shapes overlap

Add `"intersect": true` to a shape to keep only what the shapes before it, in the same
part, have inside it. Use it for a form with a sharp rim or a flat face:

```json
"shapes": [
  {"type": "ellipsoid", "center": [0.06, 0.075, 0], "radii": [0.11, 0.15, 0.024]},
  {"type": "ellipsoid", "center": [-0.06, 0.075, 0], "radii": [0.11, 0.15, 0.024], "intersect": true}
]
```

These two flat shapes overlap in a leaf with a pointed tip, for an ear. To cut one side of
a head flat, as on an owl's face, use an ellipsoid far wider than the head.

- **Order matters.** It cuts the shapes before it as one blended form. Shapes after it are
  added whole.
- **Clay only.** A `plate` or a kept mesh before it is an error, so put those after it.
- **Only this part changes.** `subtract` cuts everything in its shell instead.
- `blend` on it rounds the new edge. The default is 0, as sharp as the voxel allows. A rim
  thinner than two voxels comes out ragged, so round it or use a `plate`.

## Separate objects

Set `"surface": "separate"` on anything the creature wears, holds or lives in and could
be without:

```json
{"uid": "shell", "part": "prims", "surface": "separate",
 "mount": {"bind": ["r0", "r1", 0], "theta": 90, "depth": 0},
 "params": {"shapes": ["..."]}}
```

- **It is a solid of its own.** Clay never fuses it with the animal, and its `subtract`
  shapes hollow out only the object. Build a shell this way instead of carving the
  body, which leaves thin walls.
- **It has a bone,** named after its `uid` (`shell`, or `shell_L` and `shell_R` for a
  pair). The bone hangs from the mount, so the animal carries it.
- **To leave it behind,** [hold](holds.md) its bone to `scene` and move the
  animal. To pass it to a hand, hold it to that hand. For a clip that starts without it,
  move its bone away with a track.
- **In the game export** each detail level has a mesh for the animal and one for each
  object, such as `shell_LOD0`, on the same skeleton. A game can hide it, swap it or
  parent another model to its bone. The sidecar lists `objects`. They share the
  animal's texture.
- **Whatever hangs from its bone goes with it,** such as an anemone on the shell. Skin
  that joins the object to the animal stays with the animal.
- `check` judges the animal and each object alone. Either fails if it is in loose bits,
  even where a bit rests on the other. An object with no surface left at some detail
  level fails too.
- `check` warns when painted or smoothed skin makes an object follow the animal's bones,
  because it would stretch when the two part.

A `--dense` build and the Blender handoff keep everything in one mesh. If you edit the
exported file elsewhere, keep an object on the same skeleton with the same shape keys, or
remove the `globberator` extras from its node. The engine refuses a marked mesh it
can't put back in its detail level.

## Declare how each connection must hold

`surface` decides how the clay is meshed. `connect` states what the
exported mesh must show where an item meets something else, and the build
rechecks it on every LOD. A version 2 recipe accepts both on limbs and parts.
Give one connection or a list of them:

```json
{"uid": "barbel_a", "connect": [
  {"mode": "weld"},
  {"mode": "clear", "to": "barbel_b", "gap": 0.02}
]}
```

| `mode` | Holds when | Fails with |
| --- | --- | --- |
| `weld` | The item and its target share triangles on every LOD, and the seam between them does not tear in sampled clip poses. | `attachment.detached`, or `attachment.seamStretch` with the clip and time |
| `overlap` | A separate shell stays within one voxel of its target's surface, or inside it, at rest and at sampled clip poses. | `attachment.detached`, with the clip and time of the worst frame |
| `clear` | The two share no triangles and stay at least `gap` apart (default one voxel) at rest and at sampled clip poses. | `attachment.fused`, or `attachment.tooClose` with the clip and time |

`to` names limbs, parts, authored joints (meaning their tree) or `body`. It
defaults to the host: the `on` or `onLimb` part, the joint tree behind a joint
socket, otherwise the body. A paired item uses its own side's copy; an unpaired
item uses both. `gap` applies only to `clear`. Without `connect`, an
independent shell is measured as an `overlap` with its host and anything else
as a `weld`. These implied connections are reported but do not gate the build.

Being inside counts only for the named target's own closed shell. Clay fused together is
one shell, so inside a leg counts as inside the body it grows from. An item inside some
other piece is not seated, and an item inside a `clear` target, or around it, has no gap.
A shell with a hole has no inside: the level is marked `openShell` and for that shell only
distance and crossing are judged.

Measurements use the `_REGION` tag each exported vertex carries, so a failure
names the attachment rather than counting mesh pieces. A part lifted clear of
a flank can still pass the detached geometry gate, which only counts
disconnected pieces. The report's `connections` lists each connection's kind
(`limb`, `mount`, `socket` or `seam`), mode, targets and, per LOD, shared
triangles, distances and faults. `check` adds the blocking `connections` gate
when any connection is authored. Membrane rails appear as `seam` rows taken
from the membranes report. The membranes gate covers them.

A declared weld's seam edges each join one of the item's vertices to one of
its target's. In every sampled clip pose each seam edge's stretch is divided by
the stretch of the target edges beside it, so a body that stretches as it
bends does not count as a tear. The weld fails above 4 times or below a
quarter. Each LOD row reports `seamEdges`, `maxSeamStretch` (raw),
`maxSeamOpening` (metres) and `seamTear` (the lowest and highest relative
ratio). A part reweighted to the wrong bone still shares triangles at rest but
fails here in motion.

Renaming an instance rewrites each `connect.to` that names it. Removing one
that a connection names is refused until that connection changes.

## Slide a part along a line

`slide` in a `prims` part's `params` gives it a bone of its own and two limits:

```json
{"uid": "blade", "part": "prims", "orient": "surface", "inset": 0.12,
 "connect": [{"mode": "overlap", "to": "body"}],
 "params": {"slide": {"axis": [0, 1, 0], "range": [0, 0.11]},
            "shapes": [{"type": "plate", "length": 0.2, "width": 0.05}]}}
```

- `axis` is a direction in the part's frame. With `orient: "surface"`, `[0, 1, 0]` is
  straight out of the body. Right-side copies mirror it.
- `range` is the least and most distance from where the part is built, in recipe units.
  It must contain 0.
- **Move it** in a clip with `"bone:blade_L.slide": [[0, 0], [0.5, 0.11], [1, 0]]`:
  time, then distance. A key past a limit is refused.
- **Keep it seated** by sinking the part (`inset`) deeper than it slides out. `check`
  warns when a sliding part leaves its host in a clip. Add `connect` in `overlap` mode,
  as above, to make that a failure.
- **It may be drawn all the way in.** A part inside the body counts as attached. One that
  never comes out in any clip is listed under `buried`.
- **Telescope** by mounting one sliding part on another with `on`.
- **A kept mesh on a `chain`** can slide and bend at once, like a tongue. A `plate` never
  bends.
- **Use a `plate` or a kept mesh.** Clay is one skin with the body, so a clay part
  stretches the skin instead of sliding.
- The build report lists how far each part went under its clip's `slides`, with
  `pastLimit` if a hold or raw translation took it too far and `offLine` (the largest
  distance and when) if one took it sideways off its line. The GLB's scene extras
  carry each axis and range in meters.

The line is straight and fixed to the host. Some things that look like slides aren't:
a cat's claw turns about its last joint, so use a hinge, and most turtles fold the neck
into an S to pull in the head, so bend the neck. A shoulder blade or the root of a
flipper follows the curve of the body under it: use a [glide](glides.md).

## Keep weights within connected regions

Automatic skinning lets every nearby primitive pull a vertex, so a limb set
close beside another can take its weight even when `clear` keeps them apart.
Set `skin.transfer` to `"connected"` to keep each export region's weights on
bones of regions the connection graph links: each instance with its host, and
the authored `weld` and `overlap` targets. `clear` targets are never linked.
Both the initial solve and `skin.diffusion` respect the graph, so weight
cannot hop from one appendage across the body to another. `skin.paint` runs
afterwards and can still assign any weight on purpose. The default,
`"proximity"`, leaves the weights as they were.

```json
{"skin": {"transfer": "connected"}}
```

Either way the report's `skinTransfer` lists the influence that crosses
unconnected regions: per owning `region` and source region `from`, the
vertices affected and their largest and mean share of weight. With
`"connected"` it was pruned (`pruned: true`); otherwise it shows what would
be. `beyondRoot` lists, per clay join, the vertices of other surfaces that
carry at least 5% weight from the appendage's bones past the join's root
(`rootReach` along the first bone plus the blend radius). Surfaces that hang
from the appendage, such as a web on its joints, count as its own.

## Refine the weights

`describe --skin` lists the available brushes. `skin.paint` runs after automatic
skinning. The strokes can deliberately assign weight to any bone, even across
shells. Smoothing follows triangle edges and therefore stays on each shell.

Use `region.dominant` to limit a stroke to vertices whose largest current weight
belongs to a named bone. The filter combines with spatial limits such as
`within` and `along`. Omit the side suffix to resolve a mirrored pair.
Use `region.bone` to specify the spatial frame for a smoothing stroke.

To prevent a shoulder from pulling skin on the trunk, an `exclude` stroke
can follow any smoothing strokes. Replace the names with those from
`describe RECIPE`.

```json
{
  "op": "exclude",
  "bone": "fore_upper",
  "to": "chest",
  "region": {"dominant": "chest"}
}
```

The stroke removes the specified influence and redistributes it proportionally
among the others. If it was the sole influence, the required `to` bone takes
its place. A soft region edge reduces the amount removed. Later strokes may
reintroduce a removed influence. For direct reassignment to a particular bone
use `transfer`. Check the affected area with `render --bone` and the bent poses
with `rom --joints`.

## Diffuse skin weights over the surface

Enable `skin.diffusion` when neighbouring pieces tug on one another across
air gaps. Omit it to keep proximity skinning. With full diffusion each clay
vertex starts from the nearest additive primitive's bone or interpolated
chain weights. Every pass mixes the current weights with those of the
vertex's direct neighbours along triangle edges and pulls the result back
toward the original primitive weights. Each pass keeps the four largest
influences and normalizes them. Separate shells and disconnected islands
have no edges between them. Direct meshes retain their authored weights.
Paint runs last.

| Control | Default | Effect |
| --- | --- | --- |
| `iterations` | 8 | 1–256 passes. More passes spread influence over more edges. |
| `anchor` | 0.15 | Fraction of the original primitive weights retained in each pass. At 1 the seed stays fixed, at 0 it diffuses freely. |
| `strength` | 1 | Blend the resulting weights into the original proximity skin. At 0 the original weights are unchanged. Intermediate values retain some proximity influence across gaps. |
| `regions` | empty | Per-bone overrides for `strength` and `anchor`. The largest initial primitive influence selects a vertex's region before diffusion. Use exact bone names, including side suffixes. |

To apply diffusion locally, set the global strength to zero and raise it on
the affected regions. Both `anchor` and `strength` range from 0 to 1.

```json
{
  "skin": {
    "diffusion": {
      "iterations": 12,
      "strength": 0,
      "regions": [
        {"bone": "fore_upper_L", "strength": 1, "anchor": 0.2},
        {"bone": "fore_upper_R", "strength": 1, "anchor": 0.2}
      ]
    }
  }
}
```

Inspect a bent pose for a crease at the boundary of a strong override. If
the surfaces have fused at rest, change their shape or `surface` setting
first. Diffusion follows existing connectivity.

## Override a joint pivot

`rig.pivots` maps exact bone names to absolute `[x, y, z]` positions in
recipe units before the ground shift and export scaling. The ground origin
`root` is fixed. Each entry overrides automatic centering and the item's
`pivot` setting. The mesh, skin weights and all other heads stay in place.
Moving a joint changes the adjacent segment lengths and potentially its IK
reach. Recheck the resulting motion.

```json
{"rig":{"pivots":{"fore_upper_L":[0.12,0.67,0.31]}}}
```

The `pivots` array in the build report identifies overrides by `source`
equal to `rig.pivots`. Its `from` and `to` coordinates include the ground
shift. Subtract `groundShift` from the reported Y coordinate before reusing
a pivot in a recipe.

## Articulation

`articulation` on a limb says how it bends, so motion does not depend on which
part the limb came from. Every field is optional.

```json
"articulation": {
  "root": [0, 150],
  "joints": [{"bend": [10, 115], "axis": [0.2, -0.98, 0.08]}, {"bend": [0, 115]}],
  "poses": {"stand": "stowed", "move": "stowed", "stowed": [74, 56], "air": "rest"},
  "sweptFlight": true
}
```

- `root` limits how far the first joint turns, in degrees.
- `joints` has one entry for each inner joint, from the root outward. `bend` is
  its minimum and maximum bend in degrees. `type` is `hinge` or `ball`.
  `limbs[].bendLimits` still overrides `bend`.
- `axis` is the direction a joint turns about. Write it in the same frame as
  `segments`, for the left or unpaired limb. The right side is mirrored. The
  joint then turns only about that axis, even when the resting limb already bends
  another way, and its bends and limits are measured around it by the right-hand
  rule. Without an `axis`, the resting bend sets the direction. A ball joint
  takes no axis, and an axis along the bone is refused.
- `poses` names what the limb does while it stands (`stand`), moves on the ground
  (`move`), is put away (`stowed`), flies (`air`) or swims (`water`). A pose is one
  bend per inner joint in degrees, `"rest"`, or the name of another pose. A bend
  is measured from a straight joint.
- A wing can hold different bends in `stand`, `move` and `water`. The bends set
  how far the elbow and wrist close, and the engine keeps the fold along the
  flank. `"flank"` lets the engine choose the angles too. A wing's `air` pose can
  only be `"rest"`, because it flaps from its resting shape.
- Only a wing takes `stand` and `move`. Other limbs follow their gait.
- `stowed` is used only where another pose names it.
- `sweptFlight` keeps a wing's resting sweep in the flapping and gliding poses.

A field that does not fit the limb stops the build and names the limb and field.
