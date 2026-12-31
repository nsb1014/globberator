# Surface relationships and skin weights

`surface` beside `uid` controls meshing and automatic weights, not bone parents. For weight bleed, see [connected transfer](#keep-weights-within-connected-regions), [diffusion](#diffuse-skin-weights-over-the-surface) and [paint](#refine-the-weights). Weights cannot separate fused surfaces. A rest pose or geometry change can create a gap; an independent shell prevents fusion; a [join floor](clay-detail.md#keep-an-empty-gap-between-flexing-parts) changes the distal fillet, not intersecting solids. Masks select vertices, not weights. For folds, see [skinSpread](limb-shape.md#let-the-skin-follow-a-deep-swing) and [mend](mend.md).

| surface | Result |
|---|---|
| joined (default) | Growing limb. `rootReach` restricts root blend for boned items. Intersections may fuse farther. |
| continuous | Embedded length. Host blend throughout, using primitive radii and weight falloff. Mount unchanged. |
| independent | Sliding plate or ear. Each instance has its own shell; only its primitives contribute automatic weights. |
| separate | Removable, independent with its own bone and mesh ([objects](#separate-objects)) |

Tips and `on`/`onLimb` parts inherit the shell unless independent. Subtraction stays within the shell. Direct meshes retain connectivity. Parts without a bone follow the host.

## Separate objects

```json
{"uid":"shell","part":"prims","surface":"separate","mount":{"bind":["r0","r1",0],"theta":90,"depth":0},"params":{"shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.16,0.08,0.18]}]}}
```
Each object has its own solid and local subtraction. Its UID bone (with `_L`/`_R` when paired) follows the mount with descendants, not animal skin. [Hold](holds.md) it to a scene or hand.
There is one object mesh per LOD (e.g. `shell_LOD0`), shared skeleton and texture, and sidecar `objects`. Dense and Blender exports use one mesh. External edits must preserve skeleton and shape keys or remove node `globberator` extras. Incompatible marked LODs are refused. `check` tests separate connectivity; empty LODs fail and animal bone weights on objects warn.

## Declare how each connection must hold

`connect` accepts an object or list. `check` fails violations at sampled clips and LODs:
```json
{"uid":"barbel_a","connect":[{"mode":"weld"},{"mode":"clear","to":"barbel_b","gap":0.02}]}
```

| mode | Requirement at rest/sampled poses, every LOD | Failure |
|---|---|---|
| weld | Shared triangles, seam intact | attachment.detached / attachment.seamStretch |
| overlap | Separate shell within voxel of target/inside | attachment.detached |
| clear | No shared triangles, gap ≥gap (one voxel default) | attachment.fused / attachment.tooClose |

Failures name clip and time (worst for overlap and clear). `to` names a limb, part, joint tree or body. The default is its host (`on`, `onLimb`, socket tree or body). Paired items use their own side; unpaired items use both. `check --only pieces` measures implied connections as advisory findings; build measures only explicit connections. Only the named closed target counts as inside. Fused clay is one shell. Open shells measure distance and crossing only; enclosing a target in `clear` does not count as a gap. Weld detects seam stretch greater than four times or less than one quarter of adjacent edge stretch.

<!-- core-end -->

## Slide a part along a line

`params.slide` on `prims` adds its own bone:
```json
{"uid":"blade","part":"prims","orient":"surface","inset":0.12,"connect":[{"mode":"overlap","to":"body"}],"params":{"slide":{"axis":[0,1,0],"range":[0,0.11]},"shapes":[{"type":"plate","length":0.2,"width":0.05}]}}
```
`axis` uses part axes (Y outward for surface orientation; right mirrors). `range` uses recipe units from rest and includes 0.
`"bone:blade_L.slide":[[0,0],[0.5,0.11],[1,0]]` uses seconds and distance in recipe units. Out-of-range keys are refused. Inset greater than extension keeps the part seated. Detachment warns or fails explicit overlap. Retracted parts remain attached; always hidden parts count as buried. `on` supports telescoping; kept meshes on a chain slide and bend, rigid plates cannot bend. Independent clay avoids stretching fusion. Clip `slides` reports `pastLimit` (hold or raw translation excess) and `offLine` (sideways distance and time). Extras record axis and range in metres.
A slide follows a straight host-fixed line. For curved surfaces use a [glide](glides.md).

## Keep weights within connected regions

`skin.transfer:"connected"` (default `proximity`) limits candidate bones to the item, host and declared weld or overlap partners. Paint overrides it. `skinTransfer` reports what it removes or would remove. `beyondRoot` identifies body skin following a limb past its root.

## Refine the weights

`describe --skin` lists brushes. Paint runs last and can affect any bone across shells. Smoothing follows edges. `region.dominant` selects largest current weight, with `within` or `along`; unsuffixed names mirror. `region.bone` supplies the smoothing frame.
```json
{"op":"exclude","bone":"fore_upper","to":"chest","region":{"dominant":"chest"}}
```
`describe RECIPE` lists names. `exclude` redistributes proportionally (`to` is required for sole influence). Soft edges reduce removal, and later strokes may restore influence. `transfer` reassigns directly. Verify with `render --bone` or `rom --joints`.

## Diffuse skin weights over the surface

Use `skin.diffusion` when pieces tug on one another across a gap. Weights spread along skin edges, not through air. Kept meshes stay unchanged. Paint runs last.

| Control | Default | Effect |
|---|---|---|
| iterations | 8 | 1–256 passes. More passes spread farther. |
| anchor | .15 | Fraction of original primitive weights retained each pass. 0 allows free diffusion, 1 fixes the seed. |
| strength | 1 | Blend into original proximity weights. 0 leaves them unchanged; intermediate values retain cross-gap influence. |
| regions | empty | Largest initial influence chooses the region. Override strength and anchor per exact bone, including suffix. |

`anchor` and `strength` range from 0 to 1. For local diffusion set global strength to 0:
```json
{"skin":{"diffusion":{"iterations":12,"strength":0,"regions":[{"bone":"fore_upper_L","strength":1,"anchor":0.2},{"bone":"fore_upper_R","strength":1,"anchor":0.2}]}}}
```
Strong overrides may crease at boundaries. Diffusion cannot unfuse clay.

## Override a joint pivot

`{"rig":{"pivots":{"fore_upper_L":[0.12,0.67,0.31]}}}`: uses recipe XYZ units. Skin and other joints stay unchanged; adjacent bone lengths change. Root cannot move.
Use exact ungrounded `toRecipe` (report `pivots`) or non-root `rest` from uncaged `rig inspect`. `fromRecipe` and `toRecipe` are unrounded pre-cage coordinates. Legacy `from`, `to` and `groundedRest` are grounded display values, possibly before sculpting. Caged `rest` is post-cage ([cages](cages.md)), not an override coordinate.

## Articulation

Generated `articulation` uses the mirrored segment or mount frame. Undeclared limits are zero but editable. `loose.NAME.max` bounds radial motion of a generated loose-skin carrier in its posed host frame; it has no independent rotation or scale. See [types and ranges](skeleton.md#constraints).
```json
"articulation":{"first":{"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":55,"twist":[-25,25]},"joints":[{"bend":[10,115],"axis":[0.2,-0.98,0.08]},{"bend":[0,115],"axis":[1,0,0]}],"last":{"type":"hinge","axis":[1,0,0],"min":-25,"max":35}}
```
`each` is shared. `first`, `last` and indexed inner `joints` override it; null inherits. Paired limbs share declarations; duplicates are refused. Inner `bend:[min,max]` with `axis` defines signed geometric bend of assembled spans, not Euler angles. `bendLimits` supplies the range if not duplicated. Explicit axes resolve near-straight ambiguity. Otherwise use a local hinge, swing or framed free constraint.
Procedural `poses` uses inner bend degrees from straight, `"rest"` or a pose name for `stand`, `move`, `stowed`, `air` and `water`. `stowed` applies only when referenced. Wing `"flank"` folds automatically; air `"rest"` holds rest. `sweptFlight` retains sweep. Role and articulation select no action; direct tracks are independent. An invalid field stops the build and names the limb and field.
