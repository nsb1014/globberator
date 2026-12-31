# Move a limb's root over the body

Curved clay travel depth/orientation, e.g. scapula; straight movement: [slide](rig-controls.md#slide-a-part-along-a-line).

```json
"rig":{"glides":{"scapula":{"bone":"fore_0","pair":true,
 "along":{"way":[0,0,1],"range":[-0.09,0.09]},"across":{"way":[0,1,0],"range":[-0.04,0.04]}}}},
"motion":{"clips":{"prowl":{"from":"rest","ground":false,"length":1.2,"loop":true,
 "tracks":{"bone:fore_0_L.glide":[[0,-0.06,0],[0.6,0.07,0.03],[1.2,-0.06,0]]}}}}
```

The glide has its own range; stay-end solves within joint ranges.

## Write a glide

- `bone`: first limb/part bone; `pair`: mirrors, omit suffix.
- `along` (optional crossing `across`): `way` recipe-space direction projected onto surface; `range` signed distance in recipe units incl. 0.
- `on`: clay part, default body. `end`: stay=retain authored end (legs default), free=move limb (others default).
- `blend`: skin influence distance, default fits range; too short refused.

## Move it

`bone:NAME.glide` [t,along,(across)] clip keys; out of range refused. [Driver](drivers.md) value keys; schedule `overlay` plants retained. [motion clear](clear.md) root/joint shift. Stay solves root/body corrections unless explicit leg rotation. Summed tracks/drivers clamp (`cutShort`); auto carrier e.g. `fore_glide_L` unkeyable, segment lengths fixed.

## Read the result

Clip `glides` travel plus:
- `cutShort`: reduce/widen range. `endOff`: movement/time of unreachable endpoint; less glide/change pose/free end.
- `endPointError` recipe units, `endTurnError` degrees at baked keys before skin; not GLB guarantee.
- `skinMovedAfter`: pad/[soft](soft.md)/limb-following shape displaces/turns (`degrees`) host; avoid there.
- `squeezedFlat`: flattened host/time; reduce bend/shape. `tooClose`: nearby glides exceed skin span, reduce simultaneous travel or separate mounts.
- Build `glides`: effective `blend`, boundary `gap`, neighbors `beside`, `crowded`=insufficient skin.

## Look at the skin

`try RECIPE --clip prowl --paths fore --views side,front`; `motion deform GLB --bones fore_0_L,ribs` first/last percentiles per LOD, [diagnose/like](motion-audit.md#check-deformation-on-every-lod-motion-deform) same patch. 

## Limits

Stepwise from root, no gap/far thin-side jumps; ends/sharp turns refuse with attainable range. Follows host bones/bend shapes, not [loose](loose.md)/pads/pressed soft/limb-follow shapes (`overLoose`/`skinMovedAfter`). Skin eases/stretches/gathers, no separate sliding layer; same-driver [bulge](shapes.md). No cage/kept mesh/[linked](links.md) part.

## In the exported file

Baked ordinary carrier bone; scene extras `glides` ranges metres; runtime must find surface independently.
