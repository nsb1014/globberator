# Let skin give way under a limb

When a flipper presses a belly or a thigh folds against a flank, `soft` lets selected clay skin indent and redistribute volume beside the contact. It works across authored clips. It is a local tissue approximation, not a reason to widen anatomy or accept a wrong pose.

```json
"soft": {"belly": {"by": ["fin"], "depth": 0.05}}
```

See it: `globberator try RECIPE --clip CLIP --out DIR`.

## Which tool

| Problem | Use |
| --- | --- |
| Contact from another part of the same creature | `soft` |
| Contact with flat ground | [pads](pads.md) |
| Free skin oscillation | [loose](loose.md) |
| Pinched bend or joint fold | weights or [motion mend](mend.md) |
| Artist-authored bulge following a joint | [shape](shapes.md) with `follow` |
| Limb penetrating deep into bone/body | edit the pose or [motion clear](clear.md), plus limited soft compression if appropriate |

## Say what gives

All geometric lengths are recipe units; timing is seconds.

| Key | Default | Meaning |
| --- | --- | --- |
| `by` | required | Pressing part/limb UIDs; unsided name includes both. |
| `depth` | required | Maximum indentation, capped at 0.4 of local body thickness. |
| `mask`, `frame`, `radius` | whole trunk | Select skin ([sculpting](sculpting.md)). |
| `protect` | none | Firm skin (e.g. over bone); applies across all soft areas. |
| `falloff` | 6 voxels or 2× depth | Fade distance. |
| `bulge` | 1 | Share of displaced volume redistributed (0 none). |
| `spread` | 2× edge | Distance over which most volume redistributes. |
| `ease`, `release` | 0.07, 0.1 | Seconds before touch for geometric anticipation, then recovery; both 0 follows contact directly. |
| `edge` | min(3× depth, 0.4× thickness) | Skin drawn inward beyond limb edge; lower bound 0.75× depth. |
| `shapes` | 24 | Morph budget across all clips. |
| `pair` | false | Mirror mask. |
| `physical`, `materials` | none | Optional prescribed material limits below. |

For a visible ring around the dent, try wider `spread`, `falloff` and `edge`; compare residual overlap as well as appearance. A bounded protection has a nested mask, e.g. `"protect": [{"mask": {"sphere": [0.1, 0.3, 0.2]}, "radius": 0.04}]`. Use the [motion touch](touch.md) `restAt` point to place a mask: divide exported metres by `metersPerUnit` and subtract the build report's recipe-unit `groundShift` from Y.

## Prescribed-pressure material

When normal pressure is known or estimated, cap local indentation using a material independent of visual [material](material.md). This reuses contact masks, protections, fades, volume redistribution and baked morphs.

```json
"soft": {
  "patch": {
    "by": ["pressing_part"],
    "mask": {"region": "body"},
    "depth": 0.06,
    "physical": {"preset": "soft", "pressurePa": 20000, "thickness": 0.2}
  }
}
```

| Physical key | Meaning |
| --- | --- |
| `preset` | rigid, soft, elastic, custom |
| `pressurePa` | Required prescribed normal compressive pressure ≥0 in Pa (N/m²). |
| `modulusPa` | Positive compressive modulus (Pa); required for custom or no preset. |
| `thickness` | Required positive thickness of compressible layer in recipe units. |
| `maxStrain` | Maximum compression fraction of thickness, 0–0.4. |
| `viscosityPaS` | Optional positive viscosity in Pa·s (causal timing below). |

Illustrative engineering presets, **not measured tissue data**:

| Preset | Modulus (Pa) | Max strain |
| --- | ---: | ---: |
| rigid | 1,000,000,000 | 0.001 |
| soft | 100,000 | 0.30 |
| elastic | 1,000,000 | 0.15 |
| custom | supplied | 0.40 |

Override modulus or max strain. The linear allowance is `thickness × min(pressurePa / modulusPa, maxStrain)`. Above, 20 kPa permits 0.04 units of indentation (0.02 m at 0.5 m/unit); rigid permits 0.000004 units. Actual depression can be smaller: contact, depth, geometry thickness, mask fades and protections still constrain it. Zero pressure permits none at full coverage.

Overlapping soft areas share the most restrictive material allowance at each assigned point in rest-normal coordinates; cap-aware morph fitting reuses shapes rather than collapsing unrelated dents. Pads and authored shapes are separate layers. Build reports give pressure, strain, analytic and resolved allowance (and metres at export scale); clip reports give deformation and residual contact. A pressure cap leaving overlap is evidence, not grounds to silently increase pressure.

This is a **one-way quasi-static cap**: it does not infer pressure from intersection, limb mass or contact area, or apply reaction force to bones. Shear, bending, muscle activation, tissue density and coupled stress are not simulated. Without physical limits the ordinary geometric behavior remains.

#### Local pressure limits in one contact

One broad contact can have different local static caps without adding dents or morphs:

```json
"soft": {
  "trunk": {
    "by": ["fore"], "depth": 0.06,
    "materials": {
      "side": {"mask": {"region": "body"},
               "physical": {"preset": "soft", "pressurePa": 20000, "thickness": 0.2}},
      "firmPatch": {"mask": {"intersect": [{"region": "body"}, {"plane": [0, 0, 0], "normal": [0, 0, 1]}]},
                    "physical": {"preset": "soft", "pressurePa": 10000, "thickness": 0.2}}
    }
  }
}
```

Each assignment inherits frame, radius, falloff (overridable), uses the same static physical fields, and fades toward geometric allowance. The strongest shared cap wins regardless of map order, including overlapping other contacts. Reported named material coverage only counts movable skin; zero coverage means no effect. Local viscosity, or local assignments under a homogeneous viscous operation, are unsupported. Use static local materials or homogeneous causal material; different contact operations remain distinct.

## Causal loading and recovery

Add `"viscosityPaS": 20000` in the physical object and omit `ease` and `release`. The time constant τ = viscosityPaS / modulusPa, seconds (0.2 s for the soft preset above). Free Kelvin–Voigt-like loading reaches ~63% of its pressure allowance after τ; unloaded recovery retains ~37%. A fleeting touch compresses less than sustained pressure.

The required smoothed dent is a unilateral stop: loading stops as soon as the skin meets a shallow target; deeper retained depression recovers toward it, or zero when contact leaves. For fixed required depth d below free allowance D, time to reach d from unloaded is `-τ × ln(1-d/D)`. Even sustained pressure can leave deeper contacts unresolved.

Moving stops and allowances interpolate between keys, with bounded substeps (up to 480/s, max 128/interval) and cap projection. Swelling follows actual depression. Loops solve a repeating response; one-shots begin unloaded even if already touching, without assumed history or extra settle time. Higher fps resolves faster target changes.

The clip `creep` row reports τ, moving-stop substep, initialization, raw start/end, final stop, peak lag/retained depression/cap projection with times, and loop pre-morph seam, period residual, root error bound and solve passes. `realizedPeakStartUnits`/`realizedPeakEndUnits` measure saved shapes and pads. Slow yielding may leave more penetration; the pressing part does not move in response. Without viscosity, geometric timing (even for static physical pressure) remains.

## Read the result

Each clip's `soft` row measures the finished skin with all areas and pads:

- `pressed`, `time`, `touches`: maximum inward depth, time, share of touching keys.
- `volume`: displaced `in` and redistributed `out`, cubic recipe units, closed skin at peak time, excluding pad volume; `noRoomFor` means nowhere for displaced volume to go.
- `off`: max/mean deviation of baked shapes from solved dents, time; `ranOut` flags the morph budget (warned by check).
- `noDent`: touching limb with no dent anywhere in the clip, due to `firm` protection/outside mask, `pressureLimit`, or `small` slight/joint-adjacent contact. Unlisted limbs can still lack dents at some times. Raising depth alone won't help these causes.
- `stillIn`: residual overlap above one tenth of depth, by/when/which, sampled at worst moments and between keys; `asBuilt` is rest overlap, `doubt` explains uncertainty. Check warns. If `pressed` is 0, deep burial, joint adjacency or material limits/lag may explain it. Adjust motion rather than blindly raising depth. Use [motion touch](touch.md) on clay or actual exported GLB LODs.

Build `soft.area` is affected skin, `thin` fraction too thin for full depth.

## Limits

- Approximate geometric volume preservation (within about a tenth where room exists), not coupled tissue simulation. Opposed contacts can press simultaneously up to depth.
- At a shared joint the dent fades. If a limb bends away from its pivot, inspect weights (`render RECIPE --bone NAME`), weightFalloff/[paint](rig-controls.md), and mount.depth/joint placement; use mend for deep creases. Soft cannot fix inaccurate joints.
- Pressing limb itself does not deform unless assigned its own soft area. Rest overlap is preserved; a limb buried beyond depth is ignored.
- Overlapping areas are solved in written order, with combined depth capped by the deepest one and shared material caps above.
- Soft follows glides, links, bend shapes and loose skin; pads come after. `skinMovedAfter` warns of dents moved by a gliding root; protect the affected skin.

## In the exported file

Clay dents are baked morph targets `soft_NAME_1` onwards, aiming for error within about 1/20 of depth unless the shape budget is exhausted. Depth caps persist between keys. Runtime poses do not generate new dents. Each target costs file size/GPU work; a sweeping contact needs more targets than a resting one.
