# Let skin give way under a limb

`soft` dents selected clay skin under contact and redistributes nearby volume throughout authored clips.

## Which tool

Soft models creature contact; [pads](pads.md) model ground compression; [loose](loose.md) adds free springs. Weights and [mend](mend.md) alter joint folds, and a [shape](shapes.md) can make a joint-following bulge. Soft has a bounded dent depth and does not resolve deep body penetration; [clear](clear.md) or authored pose changes alter the motion.

## Say what gives

`"soft":{"belly":{"by":["fin"],"depth":0.05}}`. Lengths are in recipe units and time is in seconds.

| Key | Default and meaning |
|---|---|
| `by` | Required pressing UIDs. An unsided name includes both sides. |
| `depth` | Required maximum indentation, at most 0.4 of local thickness. |
| `mask`, `frame`, `radius` | Whole trunk by default ([sculpting](sculpting.md)). |
| `protect` | Firm skin, across all soft areas. |
| `falloff` | 6 voxels or twice depth. |
| `bulge` | 1; share of displaced volume redistributed (0 means none). |
| `spread` | Twice edge; redistribution distance. |
| `ease`, `release` | 0.07 and 0.1 seconds of anticipation and recovery. Both 0 follow contact directly. |
| `edge` | Smaller of 3 × depth or 0.4 × thickness; at least 0.75 × depth. Inward movement beyond the limb's edge. |
| `shapes` | 24 morphs across clips. |
| `pair` | False; mirror mask. |
| `physical`, `materials` | Optional pressure limits. |

Bounded protection: `"protect":[{"mask":{"sphere":[0.1,0.3,0.2]},"radius":0.04}]`. Convert touch `restAt` from metres by dividing by scale, then subtract `groundShift` (recipe units) from Y.

## Prescribed-pressure material

Static normal pressure is independent of visual material: `"physical":{"preset":"soft","pressurePa":20000,"thickness":0.2}`.

| Key | Meaning |
|---|---|
| `preset` | rigid, soft, elastic or custom |
| `pressurePa` | Required pressure, at least 0 Pa. |
| `modulusPa` | Greater than 0 Pa. Required for custom or no preset. |
| `thickness` | Required positive thickness, recipe units. |
| `maxStrain` | Compression fraction, from 0 to 0.4. |
| `viscosityPaS` | Optional positive viscosity in Pa·s, for causal loading. |

Illustrative presets give modulus (Pa) and maximum strain: rigid = 1e9 / 0.001, soft = 1e5 / 0.30, elastic = 1e6 / 0.15, custom = supplied modulus / 0.40. Either value can be overridden.

The allowance is `thickness × min(pressurePa/modulusPa,maxStrain)`. For example, 0.2 units × 0.2 = 0.04 units (soft at 20 kPa); rigid gives 0.000004 units. Contact, depth, local thickness, fades and protection may reduce the result. Zero pressure gives no depression at full coverage.

Overlapping areas use the strictest rest-normal cap. Cap-aware morph fitting reuses shapes without merging unrelated dents. Pads and authored shapes are separate. The build reports pressure, strain, and analytic and resolved allowances including metres. The clip reports deformation and remaining contact.

The solver does not infer pressure, bone reaction, shear, bending, muscle, density or coupled stress. Without pressure limits, the geometric behavior is unchanged.

#### Local pressure limits in one contact

```json
"materials":{"side":{"mask":{"region":"body"},"physical":{"preset":"soft","pressurePa":20000,"thickness":0.2}},
 "firmPatch":{"mask":{"intersect":[{"region":"body"},{"plane":[0,0,0],"normal":[0,0,1]}]},
 "physical":{"preset":"soft","pressurePa":10000,"thickness":0.2}}}
```

Local assignments in one soft op do not add dents or morphs. They inherit `frame`, `radius` and `falloff`, which can be overridden. They fade to the geometric allowance and share the strictest cap, independent of map order. Coverage counts movable skin only; zero has no effect. Local viscosity and local assignments under a homogeneous viscous op are unsupported. Distinct contacts remain separate.

## Causal loading and recovery

Set `viscosityPaS:20000` and omit `ease` and `release`. The time constant τ is viscosity divided by modulus (0.2 seconds in this example). With Kelvin–Voigt-like loading, the depression reaches 63% after τ; unloaded recovery retains 37% after τ.

The smoothed required dent is a one-sided stop. During loading, depression stops at a shallower target. A deeper depression recovers to the stop, or to zero after release. For fixed d < D, the time to d is `-τ × ln(1-d/D)`. Sustained pressure may leave overlap.

The solver allows up to 480 substeps per second and 128 per interval. It interpolates the stops and allowances, then enforces the cap. Bulge follows the depression. Loops repeat; a one-shot starts unloaded even in contact, with no history or settling. Higher frame rates resolve short changes.

`creep` reports τ, substep size, initialization, raw start and end, final stop, peak lag, retained depression, and cap projection with their times. It reports the pre-morph loop seam, period residual, root error and solve passes. `realizedPeakStartUnits` and `realizedPeakEndUnits` measure saved shapes and pads. There is no reaction motion. Without viscosity, geometric timing remains, including with static pressure limits.

## Read the result

A clip's `soft` rows measure all soft areas and pads.

- `pressed`, `time`, `touches`: maximum inward movement, time and share of touching keys.
- `volume.in`, `volume.out`: displaced and redistributed volume, in cubic recipe units, measured on closed skin at peak depression, excluding pads. `noRoomFor` means no room for displaced volume.
- `off`: maximum and mean deviation between baked and solved dents, and time. `ranOut` gives a check warning for exhausted morph budget.
- `noDent`: a touching limb never dents due to `firm` protection or outside the mask, `pressureLimit`, or `small` contact near a joint or slight contact. Other limbs may still miss at some times.
- `stillIn`: remaining overlap above one-tenth of depth, naming which part, location and time at worst and midpoint samples. `asBuilt` is rest overlap; `doubt` explains uncertainty. The check warns. If `pressed` is zero, reasons can include burial, adjacency to a joint, pressure cap or lag. [Motion touch](touch.md) can measure the clay or exported LOD.

The build's `soft.area` is affected skin; `thin` is the share too thin for full depth.

## Limits

Volume preservation is approximate (within about 10% if room exists). Opposed contacts each allow up to depth. Dents fade at a shared joint. For a fold, inspect weights, `weightFalloff`, `mount.depth` or [mend](mend.md); soft does not correct inaccurate joints. The pressing limb stays rigid unless it has its own soft area.

Rest overlap is retained; burial beyond depth is ignored. Overlapping areas solve in written order and are capped by the greatest depth and shared pressure caps. Soft follows glides, links, bend shapes and loose skin. Pads run afterward. `skinMovedAfter` reports a dent moved by a gliding root; protect that skin.

## In the exported file

Baked targets begin at `soft_NAME_1`. The error target is depth divided by 20 unless the budget is exhausted. Caps persist between keys, but no new runtime dents are generated. Sweeping contact needs more targets, file space and GPU resources than resting contact.
