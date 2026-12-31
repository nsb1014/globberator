# Surface relationships and skin weights

surface beside uid sets meshing/auto weights, not bone parents. Weight bleed: [connected transfer](#keep-weights-within-connected-regions)/[diffusion](#diffuse-skin-weights-over-the-surface)/[paint](#refine-the-weights); fused surfaces need independent geometry/[join floor](clay-detail.md#keep-an-empty-gap-between-flexing-parts). Masks select vertices, not weights; folds [skinSpread](limb-shape.md#let-the-skin-follow-a-deep-swing)/[mend](mend.md).

| surface | Result |
|---|---|
| joined (default) | Growing limb; root blend restricted by rootReach if boned; intersections may fuse farther |
| continuous | Embedded length; host blend throughout, primitive radii/weight falloff; mount unchanged |
| independent | Sliding plate/ear; own shell/instance, only its primitives auto-weight |
| separate | Removable, independent + bone/mesh ([objects](#separate-objects)) |

Tips/on/onLimb inherit shell unless independent; subtract shell-local; direct meshes retain connectivity. Boneless follows host.

## Separate objects

```json
{"uid":"shell","part":"prims","surface":"separate","mount":{"bind":["r0","r1",0],"theta":90,"depth":0},"params":{"shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.16,0.08,0.18]}]}}
```
Own solid/local subtract; UID(_L/_R) bone follows mount+descendants, not animal skin; [hold](holds.md) scene/hand.
One mesh/LOD (shell_LOD0), shared skeleton/texture, sidecar objects; dense/Blender one mesh. External edits preserve skeleton/shape keys or remove node globberator extras; incompatible marked LOD refused. check separate connectivity; empty LOD fails, animal weights on object warn.

## Declare how each connection must hold

connect object/list; check fails sampled clip/LOD violations:
```json
{"uid":"barbel_a","connect":[{"mode":"weld"},{"mode":"clear","to":"barbel_b","gap":0.02}]}
```

| mode | Requirement at rest/sampled poses, every LOD | Failure |
|---|---|---|
| weld | Shared triangles, seam intact | attachment.detached / attachment.seamStretch |
| overlap | Separate shell within voxel of target/inside | attachment.detached |
| clear | No shared triangles, gap ≥gap (one voxel default) | attachment.fused / attachment.tooClose |

Failures clip/time (worst for overlap,clear). to limb/part/joint tree/body; default host (on/onLimb/socket tree/else body); paired own side, unpaired both. check --only pieces implied connections advisory, build explicit only. Closed named target only counts inside; fused clay one shell; open shells distance/crossing only; enclosing clear no gap. Weld seam >4×/<¼× adjacent edge stretch.

<!-- core-end -->

## Slide a part along a line

params.slide on prims adds own bone:
```json
{"uid":"blade","part":"prims","orient":"surface","inset":0.12,"connect":[{"mode":"overlap","to":"body"}],"params":{"slide":{"axis":[0,1,0],"range":[0,0.11]},"shapes":[{"type":"plate","length":0.2,"width":0.05}]}}
```
axis part axes (surface Y outward/right mirrors); range recipe units from rest, includes 0.
`"bone:blade_L.slide":[[0,0],[0.5,0.11],[1,0]]` (seconds,distance), out-of-range refused. Inset >extension stays seated; detach warns/explicit overlap fails; retracted attached, always hidden buried. Telescope on; kept mesh chain slides/bends, rigid plate cannot bend. Independent clay avoids stretching fusion. Clip slides pastLimit (hold/raw translation excess), offLine (sideways distance/time), extras axis/range m.
Straight host line; curved surface [glide](glides.md).

## Keep weights within connected regions

skin.transfer:"connected" (default proximity): candidates item/host/declared weld+overlap partners; paint overrides. Report skinTransfer removes/would remove; beyondRoot body skin follows limb past root.

## Refine the weights

describe --skin brushes; paint last, any bone across shells; smooth along edges. region.dominant largest current weight, within/along; unsuffixed mirrors; region.bone smooth frame.
```json
{"op":"exclude","bone":"fore_upper","to":"chest","region":{"dominant":"chest"}}
```
describe RECIPE names; exclude redistributes proportionally (to required for sole influence), soft edges diminish, later strokes can restore; transfer direct. Verify render --bone/rom --joints.

## Diffuse skin weights over the surface

Use `skin.diffusion` when pieces tug on one another across a gap. Weights spread along skin edges, not air; kept meshes unchanged, paint last.

| Control | Default | Effect |
|---|---|---|
| iterations | 8 | 1–256 passes; more spreads farther |
| anchor | .15 | Original primitive weights retained each pass; 0 free,1 fixed |
| strength | 1 | Blend into original proximity; 0 unchanged, intermediate retains cross-gap influence |
| regions | empty | Largest initial influence chooses region; per exact bone incl suffix strength/anchor overrides |

anchor/strength 0–1. Local: global strength 0:
```json
{"skin":{"diffusion":{"iterations":12,"strength":0,"regions":[{"bone":"fore_upper_L","strength":1,"anchor":0.2},{"bone":"fore_upper_R","strength":1,"anchor":0.2}]}}}
```
Strong override may crease boundary; can't unfuse clay.

## Override a joint pivot

`{"rig":{"pivots":{"fore_upper_L":[0.12,0.67,0.31]}}}`: recipe XYZ, same skin/other joints, adjacent lengths change; root immovable.
Exact ungrounded toRecipe (report pivots) or nonroot rest uncaged rig inspect. fromRecipe/toRecipe unrounded pre-cage; legacy from/to/groundedRest grounded display, possibly pre-sculpt. Caged rest post-cage ([cages](cages.md)), not override.

## Articulation

Generated articulation segment/mount frame mirrored, undeclared zero editable. loose.NAME.max radial generated loose-skin carrier in posed host frame; no own rotation/scale. [Types/ranges](skeleton.md#constraints).
```json
"articulation":{"first":{"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":55,"twist":[-25,25]},"joints":[{"bend":[10,115],"axis":[0.2,-0.98,0.08]},{"bend":[0,115],"axis":[1,0,0]}],"last":{"type":"hinge","axis":[1,0,0],"min":-25,"max":35}}
```
each shared, first/last/indexed inner joints override, null inherits; paired shared/no duplicate declarations. Inner bend:[min,max]+axis signed geometric assembled bend not Euler; bendLimits range if not duplicated; explicit axis resolves near-straight ambiguity. Else local hinge/swing/framed free.
Procedural poses: inner bend degrees from straight, "rest"/pose name for stand,move,stowed,air,water; stowed only referenced; wing "flank" auto-fold, air "rest"; sweptFlight keeps sweep. Role/articulation no action, direct tracks independent. Invalid field stops build naming limb/field.
