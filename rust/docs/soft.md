# Let skin give way under a limb

`soft` indents selected clay skin and redistributes nearby volume under contact across authored clips. Local tissue approximation, not anatomy/pose repair.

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

Dent ring: widen `spread`/`falloff`/`edge`, compare overlap and appearance. Bounded protection: `"protect":[{"mask":{"sphere":[0.1,0.3,0.2]},"radius":0.04}]`. Mask from [touch](touch.md) `restAt`: metres / `metersPerUnit`, subtract recipe-unit `groundShift` from Y.

## Prescribed-pressure material

Prescribed normal pressure caps indentation independently of visual [material](material.md), using existing masks/protections/fades/volume redistribution/morphs.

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

Modulus/max strain overridable. Allowance `thickness × min(pressurePa / modulusPa, maxStrain)`: example 20 kPa → 0.04 units (0.02 m at 0.5 m/unit), rigid → 0.000004. Contact/depth/local thickness/fades/protections may reduce depression. Zero pressure = none at full coverage.

Overlapping areas share strictest pointwise rest-normal allowance; cap-aware morph fitting reuses shapes without merging unrelated dents. Pads/authored shapes separate. Build: pressure, strain, analytic/resolved allowance incl. metres; clip: deformation/residual contact. Remaining overlap is evidence, not permission to raise pressure.

One-way quasi-static cap; no inferred pressure (intersection/mass/area), bone reaction, shear/bend/muscle/density/coupled stress. Without physical limits, geometric behavior unchanged.

#### Local pressure limits in one contact

Local static caps within one contact; no extra dents/morphs:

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

Assignments inherit overridable frame/radius/falloff, same static fields, fade toward geometric allowance. Strongest shared cap independent of map order, incl. other contacts. Coverage counts movable skin only; zero = no effect. No local viscosity or local assignments under homogeneous viscous op: static local or homogeneous causal; distinct contact ops remain separate.

## Causal loading and recovery

Physical `"viscosityPaS":20000`, omit `ease`/`release`. τ = viscosityPaS / modulusPa (s; example 0.2). Kelvin–Voigt-like free loading reaches ~63% after τ; unloaded recovery retains ~37%. Brief touch yields less.

Required smoothed dent = unilateral stop; loading stops at shallow target, deeper depression recovers toward it (0 after release). For fixed d<D, unloaded time to d = `-τ × ln(1-d/D)`. Sustained pressure can still leave deeper contact unresolved.

Interpolated stops/allowances; cap projection, ≤480 substeps/s and 128/interval. Swelling follows actual depression. Loops repeat; one-shots start unloaded even in contact (no history/settle). Higher fps resolves faster changes.

`creep`: τ, substep, initialization, raw start/end, final stop, peak lag/retained depression/cap projection and times, pre-morph loop seam/period residual/root error bound/solve passes. `realizedPeakStartUnits`/`realizedPeakEndUnits`: saved shapes+pads. Slow yielding may leave penetration, no reaction motion. Without viscosity retain geometric timing (also static pressure).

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

Baked targets `soft_NAME_1` onward; error target ~depth/20 unless budget exhausted. Caps persist between keys; no runtime new dents. More targets/file/GPU cost for sweeping vs resting contact.
