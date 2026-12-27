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

Sink each independent shell into the body, and look for gaps with the limb stretched
all the way. A part without a bone follows its host. Give it a bone or chain to animate it
on its own.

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

`connect` says what must be true where a limb or part meets something else. `check`
then fails when it isn't, at any detail level or in any clip. Give one or a list:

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
item uses both. Without `connect`, the report's `connections` still measures each
item, but nothing fails.

Being inside counts only for the named target's own closed shell. Clay fused together is
one shell, so inside a leg counts as inside the body it grows from. An item inside some
other piece is not seated, and an item inside a `clear` target, or around it, has no gap.
A shell with a hole has no inside, so only distance and crossing count.

A weld tears when an edge across the seam stretches over 4 times as much as the skin
beside it, or under a quarter as much. The usual cause is a part whose skin follows the
wrong bone.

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

A limb close beside another can pull its skin along, because skin follows whatever
bones are near. Set `skin.transfer` to `"connected"`, and skin follows only its own
bones, its host's, and those it has a `weld` or `overlap` with. The default is
`"proximity"`. `skin.paint` runs afterwards and can still do anything.

```json
{"skin": {"transfer": "connected"}}
```

The report's `skinTransfer` lists what this removes, or would remove, and
`beyondRoot` the body skin that follows a limb past its root.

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

Use `skin.diffusion` when pieces tug on one another across a gap. Weights then spread
only along the skin, never through the air. Kept meshes don't change, and paint runs
last.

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

`rig.pivots` puts a joint at `[x, y, z]`, in recipe units. The skin and the other joints
stay. The bones beside it change length, so look at the motion again. `root` can't move.

```json
{"rig":{"pivots":{"fore_upper_L":[0.12,0.67,0.31]}}}
```

Copy the exact ungrounded `toRecipe` from the current report's `pivots`
entry, or the non-root joint's `rest` from `rig inspect` **without cages**.
The legacy `from` and `to` are display values in grounded coordinates
(and on a sculpted asset may be inherited from the unsculpted pivot fit).
Do not copy them or `groundedRest` directly into a recipe. `fromRecipe`
and `toRecipe` expose the unrounded recipe-space pivot before any later
cage reshaping. A caged inspection's `rest` is post-cage, not the location
to put directly into `rig.pivots`; see [cages](cages.md).

## Articulation

Use `articulation` to declare a generated limb's joint motion in the same
frame as its authored segments. The declaration follows the mount and
mirrors appropriately. Every undeclared joint has a zero allowed range;
this is not a permanent lock. A declared loose-skin area has its own native
radial movement bound (`loose.NAME.max`); its actual generated carrier may
move the skin within that bound in the posed host frame, not rotate or scale
independently. The same [joint types and ranges](skeleton.md#constraints)
work on generated and authored joints.

```json
"articulation": {
  "first": {"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":55,"twist":[-25,25]},
  "joints": [{"bend":[10,115],"axis":[0.2,-0.98,0.08]}, {"bend":[0,115],"axis":[1,0,0]}],
  "last": {"type":"hinge","axis":[1,0,0],"min":-25,"max":35}
}
```

- `each` is an optional shared declaration for the chain. `first`, `last`,
  and indexed inner `joints` override it; null inherits. A mirrored pair uses
  the same declarations. Avoid duplicate declarations elsewhere.
- An inner `bend: [min,max]` with explicit `axis` describes signed geometric
  bend about the actual assembled spans, not a generic Euler range.
  `bendLimits` can supply the geometric range only if it is not duplicated;
  supply an explicit axis instead of guessing a plane from nearly straight
  geometry. Use a local `hinge`, `swing` or explicitly framed `free` when
  geometric bend is not the intended control.
- `poses` names what the limb does while it stands (`stand`), moves on the ground
  (`move`), is put away (`stowed`), flies (`air`) or swims (`water`). A pose is one
  bend per inner joint in degrees, `"rest"`, or the name of another pose. A bend
  is measured from a straight joint.
- A wing can hold different bends in `stand`, `move` and `water`. The bends set
  how far the elbow and wrist close, and the engine keeps the fold along the
  flank. `"flank"` lets the engine choose the angles too. A wing's `air` pose can
  only be `"rest"`, because it flaps from its resting shape.
- Author movement on the actual limb; no gait or named action is selected from the role.
- `stowed` is used only where another pose names it.
- `sweptFlight` keeps a wing's resting sweep in the flapping and gliding poses.

A field that does not fit the limb stops the build and names the limb and field.
