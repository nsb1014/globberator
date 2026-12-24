# What Blender offers, and what we should have

A review of Blender 5.3.1's own command list, to find useful tools the Rust engine lacks.
Blender lists 2,552 commands, 83 modifiers and 29 constraints. About 1,130 of the commands
are in groups that touch modeling, rigging or animation. Dropping names that only select,
hide, copy or click leaves roughly 680, many of them variants of the same edit.

Use this as a checklist of abilities. Write our own versions from how a tool behaves and
from published methods, not from Blender's source, which is under the GPL.

## Why not copy the commands one for one

- **Most act on a selection.** They expect someone to pick vertices and see the result. A
  recipe names a part, a place or a bone instead, so that an edit survives a rebuild.
- **Many edit a finished mesh.** Our mesh is rebuilt from the recipe each time, so an edge
  loop or a knife cut has nothing lasting to act on.
- **Whatever changes the model has to export.** A game file holds bones, weights, shapes and
  keys. Anything else has to be baked into those. Views that only help an agent judge its
  work, such as motion paths, change nothing in the file.

Blender's own [MCP server](https://projects.blender.org/lab/blender_mcp) has a tool that
runs any Python in Blender. That gives an agent the whole command list, but no guidance on
which command suits a creature.

## Worth adding

In suggested order. The order is a judgment.

| Ability | In Blender | Today | Why |
| --- | --- | --- | --- |
| Body that rests its weight on a surface | Shrinkwrap constraint | A limb or a prop can `hold` skin; a belly on the ground is keyed by hand | Lying down, crawling, a chest on a branch |
| Small irregular motion | Noise on a curve | Extra keys | Idles that don't look mechanical |

## Already covered

| Blender | Here |
| --- | --- |
| Skin, Metaballs, Remesh, Decimate | Clay shapes, `voxel` and detail levels |
| Paste flipped, scale keys, reverse and time a strip | A `copy` clip with `mirror`, `speed`, `length` or `timing` |
| Boolean union, difference and intersect, Solidify, Mirror | Fused, `subtract` and [`intersect`](../rust/docs/rig-controls.md#keep-only-where-shapes-overlap) shapes, sheet thickness, `mirror` |
| Array | [Rows](../rust/docs/rows.md) |
| Curve bevel, Screw | [Sweeps](../rust/docs/rig-controls.md#sweep-a-shape-along-a-line) |
| Bend, twist, taper, smooth, displace | [Sculpting](../rust/docs/sculpting.md) |
| Stretch To, Maintain Volume | A shape's [`stretch`](../rust/docs/shapes.md#stretch-and-squash) |
| Lattice, Mesh Deform | [Cages](../rust/docs/cages.md) |
| Crease, Pinch and Draw Sharp brushes, strokes along a line | [`crease`, `ridge` and `pinch`](../rust/docs/sculpting.md#mouth-lines-lids-wrinkles-and-seams) |
| Weight paint and smoothing | `skin.paint` and [diffusion](../rust/docs/rig-controls.md) |
| Shape keys | [Shapes](../rust/docs/shapes.md) |
| Shrinkwrap constraint, for a limb or a prop | [`hold` on `skin`](../rust/docs/motion-ops.md#hold-onto-skin) |
| IK, Limit Rotation, Track To, Child Of | [Joints](../rust/docs/skeleton.md), `track` and [`hold`](../rust/docs/motion-ops.md) |
| Motion Paths, onion skins | [`try --paths`](../rust/docs/try.md#a-whole-clip-in-one-picture) |
| Spline IK, Follow Path | [`along`](../rust/docs/motion-ops.md#follow-a-curve) |
| Drivers | [Drivers](../rust/docs/drivers.md) |
| Roots that move over a curved body | [Glides](../rust/docs/glides.md) |
| Skin that a limb presses in, and that swells beside it | [Soft skin](../rust/docs/soft.md) |
| Corrective shape keys, Corrective Smooth | [`motion mend`](../rust/docs/mend.md) |
| Rigid parts and loops of bars | [Slides](../rust/docs/rig-controls.md) and [linked joints](../rust/docs/links.md) |
| Soft body jiggle | [Loose skin](../rust/docs/loose.md) |
| Separate objects | [`surface: separate`](../rust/docs/rig-controls.md) |

## Leave to Blender

- Placing single vertices, edges and faces, and retopology by hand.
- Freehand brush strokes.
- Cloth, fluid, smoke and fracture. Bake the result to bones or shapes if one is needed.
- Hair and a detailed coat, until the detail material step.
- Rendering, compositing, video editing and 2D drawing.

The [handoff](local-handoff.md) already takes a creature there and checks what comes back.

## How to add one

This is a backlog, not a list to finish. Take one row at a time and build it only for a real
edit that is slow or awkward today.

1. State what it should do on two unlike creatures.
2. Do the same edit before and after. Record the time from edit to review, whether it gave
   the intended shape or motion, and whether the rig and the other clips stayed as they
   were. A shorter recipe is a smaller gain.
3. Drop a row if no creature needs it.
