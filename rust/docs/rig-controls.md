# Surface relationships and skin weights

`surface` beside `uid` controls meshing/automatic weights, not bone parents. Weight bleed: [connected transfer](#keep-weights-within-connected-regions), [diffusion](#diffuse-skin-weights-over-the-surface), [paint](#refine-the-weights). Fused surfaces first require independent geometry or [local join floor](clay-detail.md#keep-an-empty-gap-between-flexing-parts). Masks select vertices, not weights. Deep folds: [skinSpread](limb-shape.md#let-the-skin-follow-a-deep-swing)/[mend](mend.md).

| `surface` | When to use it | Result |
| --- | --- | --- |
| `joined` (default) | Growing limb | Root blend limited by `rootReach` for boned items; intersects may fuse farther. |
| `continuous` | Embedded along length | Host blend throughout (normal primitive radii/weight falloff); authored mount unchanged. |
| `independent` | Sliding plate/ear | Separate shell per instance; only shell primitives contribute automatic weights. |
| `separate` | Removable prop/shell | Independent plus bone and export mesh; [objects](#separate-objects). |

Tips and `on`/`onLimb` parts inherit their shell unless independent. Subtraction is shell-local; direct meshes retain connectivity. Embed independent shells and inspect gaps. Parts without a bone follow their host.

## Separate objects

Removable object on stations `r0`, `r1`:

```json
{"uid": "shell", "part": "prims", "surface": "separate",
 "mount": {"bind": ["r0", "r1", 0], "theta": 90, "depth": 0},
 "params": {"shapes": [{"type":"ellipsoid","center":[0,0,0],"radii":[0.16,0.08,0.18]}]}}
```

- Separate solid, subtraction local. Bone UID (or `_L`/`_R`) follows mount with descendants, not animal skin. [Hold](holds.md) to `scene` or hand.
- One object mesh/LOD (`shell_LOD0`), shared skeleton/texture; sidecar `objects`. Dense/Blender one mesh. External edits preserve skeleton/shape keys or remove node `globberator` extras; incompatible marked LOD refused.
- `check`: separate connectivity, empty LOD fails, animal bone weights on object warn.

## Declare how each connection must hold

`connect`: one object or list; `check` fails any sampled clip/LOD violation:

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

`to`: limb, part, joint tree, `body`; default host (`on`/`onLimb`, socket tree, otherwise body). Paired uses own side, unpaired both. `check --only pieces` measures implied `connections` (advisory); build only explicit. Only named closed target counts as inside; fused clay one shell, open shells distance/crossing only. Inside/enclosing `clear` = no gap.

Weld tear: edge across seam stretches >4× or <¼× adjacent skin. Inspect both sides' weights.

<!-- core-end -->

## Slide a part along a line

`params.slide` (prims): own bone, two limits.

```json
{"uid": "blade", "part": "prims", "orient": "surface", "inset": 0.12,
 "connect": [{"mode": "overlap", "to": "body"}],
 "params": {"slide": {"axis": [0, 1, 0], "range": [0, 0.11]},
            "shapes": [{"type": "plate", "length": 0.2, "width": 0.05}]}}
```

- `axis`: part axes (surface Y outward), right mirrors. `range`: recipe-unit distance from rest, contains 0.
- `"bone:blade_L.slide": [[0,0],[0.5,0.11],[1,0]]` (time,distance). Out-of-range refused. Inset > extension to stay seated. Detach warns, declared overlap fails. Retracted attached; always hidden `buried`.
- Telescope with `on`; kept meshes on `chain` slide/bend, rigid `plate` cannot bend. Rigid/independent clay avoids stretching fusion.
- Clip `slides`: `pastLimit` hold/raw translation excess; `offLine` sideways distance/time. Extras axis/range in meters.

Straight host-fixed line. Claw may hinge, neck fold; shoulder blade/flipper sliding on curved body uses [glide](glides.md).

## Keep weights within connected regions

`skin.transfer:"connected"` (default `proximity`) limits candidate bones to item/host/declared weld or overlap partners. Paint overrides.

```json
{"skin": {"transfer": "connected"}}
```

The report's `skinTransfer` lists what this removes, or would remove, and
`beyondRoot` the body skin that follows a limb past its root.

## Refine the weights

`describe --skin`: brushes. Paint last, any bone even across shells; smooth follows triangle edges. `region.dominant` largest current influence with `within`/`along`; unsuffixed mirrors. `region.bone` smoothing frame.

Exclude shoulder influence after smoothing; names from `describe RECIPE`.

```json
{
  "op": "exclude",
  "bone": "fore_upper",
  "to": "chest",
  "region": {"dominant": "chest"}
}
```

`exclude`: redistribute proportionally; required `to` for sole influence. Soft edges reduce removal, later strokes can reintroduce. `transfer`: direct reassignment. Verify `render --bone`/`rom --joints`.

## Diffuse skin weights over the surface

Use `skin.diffusion` when pieces tug on one another across a gap. Weights spread along skin edges, not through air. Kept meshes are unchanged; paint runs last.

| Control | Default | Effect |
| --- | --- | --- |
| `iterations` | 8 | 1–256 passes. More passes spread influence over more edges. |
| `anchor` | 0.15 | Fraction of the original primitive weights retained in each pass. At 1 the seed stays fixed, at 0 it diffuses freely. |
| `strength` | 1 | Blend the resulting weights into the original proximity skin. At 0 the original weights are unchanged. Intermediate values retain some proximity influence across gaps. |
| `regions` | empty | Per-bone overrides for `strength` and `anchor`. The largest initial primitive influence selects a vertex's region before diffusion. Use exact bone names, including side suffixes. |

Local diffusion: global strength 0, raise region strength. Anchor/strength 0–1.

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

Strong override may crease at boundary; diffusion follows existing connectivity, cannot unfuse clay.

## Override a joint pivot

`rig.pivots`: `[x,y,z]` recipe units; skin/other joints unchanged, adjacent lengths change. `root` immovable.

```json
{"rig":{"pivots":{"fore_upper_L":[0.12,0.67,0.31]}}}
```

Copy exact ungrounded `toRecipe` (report `pivots`) or non-root `rest` from uncaged `rig inspect`. `fromRecipe`/`toRecipe`: unrounded pre-cage. Legacy `from`/`to` and `groundedRest`: grounded display, possibly pre-sculpt. Caged `rest` is post-cage ([cages](cages.md)), not override.

## Articulation

Generated `articulation` uses segment/mount frame, mirrors. Undeclared zero range, not permanent lock. `loose.NAME.max` bounds radial movement of generated loose-skin carrier in posed host frame, no independent rotation/scale. [Joint types/ranges](skeleton.md#constraints) as authored joints.

```json
"articulation": {
  "first": {"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":55,"twist":[-25,25]},
  "joints": [{"bend":[10,115],"axis":[0.2,-0.98,0.08]}, {"bend":[0,115],"axis":[1,0,0]}],
  "last": {"type":"hinge","axis":[1,0,0],"min":-25,"max":35}
}
```

- `each`: shared declaration; `first`/`last`/indexed inner `joints` override, null inherits. Shared mirrored pair; no duplicates elsewhere.
- Inner `bend:[min,max]` + explicit `axis`: signed geometric bend of assembled spans, not Euler. `bendLimits` supplies range only if not duplicated. Explicit axis avoids near-straight ambiguity. Otherwise local hinge/swing/framed free.
- Explicit procedural `poses`: inner bends (degrees from straight), `"rest"` or pose name for `stand,move,stowed,air,water`; stowed only when referenced. Wing `"flank"` auto-fold, air `"rest"`; `sweptFlight` retains rest sweep. Role/articulation select no action; direct tracks independent.

A field that does not fit the limb stops the build and names the limb and field.
