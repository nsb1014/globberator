# Let skin give way under a limb

`soft`: local contact dent/volume redistribution on clay, across authored clips.

## Which tool

Creature contact: soft; ground: [pads](pads.md); free spring: [loose](loose.md); joint fold: weights/[mend](mend.md); joint-following authored bulge: [shape](shapes.md); deep body penetration: [clear](clear.md)/pose, not soft.

## Say what gives

`"soft":{"belly":{"by":["fin"],"depth":0.05}}`. Lengths recipe units, time seconds.

| Key | Default/limit |
|---|---|
| by | required pressing UID(s), unsided both |
| depth | required, ≤0.4 local thickness |
| mask/frame/radius | whole trunk ([sculpting](sculpting.md)) |
| protect | firm skin across all soft areas |
| falloff | 6 voxels or 2×depth |
| bulge | 1 displaced volume redistributed (0 none) |
| spread | 2×edge redistribution distance |
| ease/release | .07/.1s anticipation/recovery; 0/0 direct |
| edge | min(3×depth,.4×thickness), ≥.75×depth, inward beyond limb edge |
| shapes | 24 morphs across clips |
| pair | false; mirror mask |
| physical/materials | optional pressure limits |

Protect bounded example `"protect":[{"mask":{"sphere":[0.1,0.3,0.2]},"radius":0.04}]`. Touch restAt metres/scale, subtract groundShift recipe units from Y.

## Prescribed-pressure material

Static normal pressure independently of visual material: `"physical":{"preset":"soft","pressurePa":20000,"thickness":0.2}`.

| Key | Semantics |
|---|---|
| preset | rigid/soft/elastic/custom |
| pressurePa | required ≥0 Pa |
| modulusPa | >0 Pa, required custom/no preset |
| thickness | required >0 recipe units |
| maxStrain | 0–.4 compression fraction |
| viscosityPaS | optional >0 Pa·s, causal |

Presets (illustrative) modulus Pa/max strain: rigid 1e9/.001, soft 1e5/.30, elastic 1e6/.15, custom supplied/.40; override either. Allowance = thickness×min(pressurePa/modulusPa,maxStrain), e.g. .2 units × .2 = .04 (20 kPa soft), rigid .000004. Contact/depth/thickness/fades/protect may lower; pressure0 none at full coverage. Overlap strictest rest-normal cap, cap-aware reusable morphs don't merge unrelated dents. Pads/authored shapes separate. Build pressure/strain/analytic and resolved allowance (incl m); clip deformation/residual contact. No inferred pressure, bone reaction/shear/bend/muscle/density/coupled stress; no cap = original geometry.

#### Local pressure limits in one contact

```json
"materials":{"side":{"mask":{"region":"body"},"physical":{"preset":"soft","pressurePa":20000,"thickness":0.2}},
 "firmPatch":{"mask":{"intersect":[{"region":"body"},{"plane":[0,0,0],"normal":[0,0,1]}]},
 "physical":{"preset":"soft","pressurePa":10000,"thickness":0.2}}}
```

Local assignments in one soft op, no extra dents/morphs; inherit overridable frame/radius/falloff; fade to geometric allowance, strictest shared cap independent of map order. Movable-skin coverage only, zero no effect. No local viscosity or local assignments under homogeneous viscous op; distinct contacts separate.

## Causal loading and recovery

viscosityPaS:20000, omit ease/release. τ=viscosity/modulus seconds (.2 example); Kelvin–Voigt-like loading 63% after τ, unloaded recovery 37% retained. Smoothed required dent unilateral stop, loading stops shallow, deeper recovers to stop/0 released; fixed d<D time to d=-τ×ln(1-d/D). Sustained pressure may leave overlap.
Interpolated stops/allowance, cap projection, ≤480 substeps/s and128/interval. Bulge follows depression; loops repeat, one-shot starts unloaded in contact, no history/settle. Higher fps for short changes. creep: τ/substep/init/raw start/end/final stop/peak lag-retained depression-cap projection with times/pre-morph seam-period residual-root error-solve passes. realizedPeakStartUnits/realizedPeakEndUnits saved shapes+pads. No reaction; without viscosity geometric timing even static caps.

## Read the result

Clip soft rows measure all areas+pads:
- pressed/time/touches max inward/time/touch-key share; volume.in/out cubic recipe units, closed at peak excluding pads; noRoomFor displaced volume.
- off max/mean baked vs solved deviation/time; ranOut morph budget check warning.
- noDent touching limb none anywhere (firm/outside mask, pressureLimit, small slight/joint-adjacent); unlisted may miss some times.
- stillIn >.1 depth residual by/when/which worst/mid samples; asBuilt rest overlap, doubt uncertainty, check warning; pressed0 can be burial/joint-adjacent/cap/lag. [motion touch](touch.md) clay or GLB tier.
Build soft.area affected skin, thin share too thin.

## Limits

Approximate volume preservation (~10% if room); opposed contacts each up to depth. Fades shared joint; weights/weightFalloff/mount.depth or [mend](mend.md) for fold, not inaccurate joint fix. Pressing limb rigid unless its own area; rest overlap retained, buried beyond depth ignored. Written-order overlap cap=max depth + shared pressure caps. Follows glides/links/bend shapes/loose; pads later; skinMovedAfter dent moved by gliding root, protect skin.

## In the exported file

soft_NAME_1 onward baked targets; error target depth/20 unless budget exhausted; caps between keys, no runtime dents. Sweeping needs more targets/file/GPU than resting.
