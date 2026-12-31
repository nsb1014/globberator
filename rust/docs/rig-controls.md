# Surface relationships and skin weights

Put `surface` beside the item's `uid` to control meshing and automatic weights; bone parents stay unchanged.
If a wrong neighbor pulls skin, use [connected transfer](#keep-weights-within-connected-regions), [diffusion](#diffuse-skin-weights-over-the-surface) or targeted [paint](#refine-the-weights); if the surfaces have fused, first separate their geometry (use `surface: independent` on adjacent limbs that must move separately, or [local join floor](clay-detail.md#keep-an-empty-gap-between-flexing-parts)). A mask selects vertices; it is not a weight correction. For deep joint folds try [skinSpread](limb-shape.md#let-the-skin-follow-a-deep-swing) or [mend](mend.md).

| `surface` | When to use it | Result |
| --- | --- | --- |
| `joined` (default) | A limb growing from a joint | The usual root blend, limited by `rootReach` on a boned appendage. Intersecting shapes can still fuse farther along it. |
| `continuous` | A feature embedded along its length | Blend with the host throughout using the primitives' regular blend radii and weight falloff. The joint stays at its authored mount. |
| `independent` | A plate, ear or other piece that must move against its neighbour | Mesh a separate clay shell for each instance. Only primitives in that shell contribute automatic weights. |
| `separate` | A thing that is not part of the animal: a hermit crab's shell, a saddle, a held stick | As `independent`, with a bone of its own and its own mesh in the exported file. See [separate objects](#separate-objects). |

Tips and `on`/`onLimb` parts inherit the shell unless `independent`. Subtract
shapes affect only that shell; direct meshes keep their connectivity. Embed
independent shells and inspect extension gaps. A part without its own bone
follows the host; give it a bone or chain for independent motion.

## Separate objects

Set `"surface": "separate"` on anything the creature wears, holds or lives in and could
be without (replace the shape placeholder with the actual object shapes):

```json
{"uid": "shell", "part": "prims", "surface": "separate",
 "mount": {"bind": ["r0", "r1", 0], "theta": 90, "depth": 0},
 "params": {"shapes": ["..."]}}
```

- The object is a separate solid: subtract shapes hollow only it, not the animal.
- Its bone is named by UID (or `shell_L`, `shell_R`) and follows its mount.
  Descendants follow it; animal skin stays with the animal. Use an authored
  [hold](holds.md) to leave it at `scene` or transfer it to a hand.
- Game export has one mesh per object per LOD (e.g. `shell_LOD0`), sharing
  skeleton and texture. The sidecar lists `objects`. Dense and Blender
  handoffs keep one mesh. External edits must retain the same skeleton and
  shape keys or remove the `globberator` extras from the object node; a marked
  mesh with incompatible LOD data is refused.
- `check` assesses each object's connectivity independently, fails empty LODs
  and warns of weights from animal bones on an object.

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

`to`: limb, part, authored joint tree or `body`; defaults to host
(`on`/`onLimb`, joint socket tree, otherwise body). Paired items use their
side, unpaired both. Without declaration, `check --only pieces` measures
implied `connections` but never fails on them; ordinary build measures only
explicit declarations. Only the named target's closed shell counts as inside; fused clay is
one shell, open shells have only distance/crossing. Inside or enclosing a
`clear` target has no gap.

A weld tears when an edge across the seam stretches over 4 times as much as the skin
beside it, or under a quarter as much. Inspect skin influence on both sides of the seam.

## Slide a part along a line

`slide` in a `prims` part's `params` gives it a bone of its own and two limits:

```json
{"uid": "blade", "part": "prims", "orient": "surface", "inset": 0.12,
 "connect": [{"mode": "overlap", "to": "body"}],
 "params": {"slide": {"axis": [0, 1, 0], "range": [0, 0.11]},
            "shapes": [{"type": "plate", "length": 0.2, "width": 0.05}]}}
```

- `axis` uses part axes (surface orientation: Y outward); right side mirrors.
  `range` uses recipe-unit distances from rest and must contain zero.
- Key with `"bone:blade_L.slide": [[0,0],[0.5,0.11],[1,0]]` (time, distance).
  Out-of-range keys refused; inset farther than extension to stay seated.
  Detachment warns; declared `overlap` makes it fail. Fully retracted parts
  count as attached; always hidden ones report `buried`.
- Telescope with `on`; a kept mesh on a `chain` can slide and bend, unlike
  rigid `plate`. Use rigid or kept independent geometry: fused clay stretches.
- Clip `slides` report excursions: `pastLimit` for hold/raw translation going
  too far, `offLine` for sideways deviation (distance/time). Scene extras
  store axis and range in meters.

The line is straight and fixed to the host. Some things that look like slides aren't:
a claw may pivot (hinge), and a retracting neck may fold rather than telescope. A shoulder blade or the root of a
flipper follows the curve of the body under it: use a [glide](glides.md).

## Keep weights within connected regions

Prevent nearby but unrelated bones influencing skin: use `skin.transfer:
"connected"` (default `proximity`). Candidate bones are the item's, host's,
and declared weld/overlap partners. Paint can override afterward.

```json
{"skin": {"transfer": "connected"}}
```

The report's `skinTransfer` lists what this removes, or would remove, and
`beyondRoot` the body skin that follows a limb past its root.

## Refine the weights

`describe --skin` lists brushes. Paint runs after automatic weights and can
assign any bone, even across shells; smoothing follows triangle edges.
`region.dominant` selects vertices by largest current influence, combined
with `within`/`along` spatial filters. Omit side suffix for mirrored pair;
`region.bone` selects smoothing's spatial frame.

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

`exclude` redistributes removed influence proportionally, using required `to`
for sole influences. Soft edges reduce removal; later strokes can reintroduce
it. Use `transfer` for direct reassignment. Check `render --bone` or
`rom --joints`.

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

Copy exact ungrounded `toRecipe` from the current report's `pivots`, or
non-root `rest` from uncaged `rig inspect`. `fromRecipe`/`toRecipe` are unrounded
pre-cage coordinates. Legacy `from`/`to` are grounded displays (possibly from
pre-sculpt fit), like `groundedRest`; don't paste them into the recipe. Caged
inspection `rest` is post-cage ([cages](cages.md)), not a pivot override.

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
- In explicitly selected procedural motion, `poses` supplies inner-joint bends
  (degrees from straight), `"rest"` or another pose name for `stand`, `move`,
  `stowed`, `air`, `water`; `stowed` is used only when referenced. Wings can
  specify `"flank"` for automatic fold; their `air` pose is `"rest"`.
  `sweptFlight` preserves resting sweep during procedural flapping/gliding.
  Neither the limb role nor this declaration selects an action; direct authored
  tracks remain independent of the optional procedural behaviors.

A field that does not fit the limb stops the build and names the limb and field.
