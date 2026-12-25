# Let skin give way under a limb

When a flipper presses a belly, or a folded thigh a flank, soft skin goes in where it is pressed and swells beside it.
Without this the limb cuts into the body. Soft skin works in every clip, wherever another part touches it.

```json
"soft": {"belly": {"by": ["fin"], "depth": 0.05}}
```

See it: `globberator try RECIPE --clip CLIP --out DIR`.

## Which tool

| What presses | Use |
| --- | --- |
| A part of the same creature | `soft` |
| The ground | [`pads`](pads.md) |
| Nothing. The skin swings by itself | [`loose`](loose.md) |
| A joint that thins or pinches as it bends, or a deep fold in one clip | [`motion mend`](mend.md) |
| A joint that bends, with a bulge you have drawn | a [shape](shapes.md) with `follow` |

If a limb goes far into bone or through the body, it is the motion that is wrong. Use
[`motion clear`](clear.md) first. Use both when a limb should rest against the body: let the skin give a
little, and turn the joints for the rest.

## Say what gives

| Key | Default | What it does |
| --- | --- | --- |
| `by` | required | The limbs or parts that press it, by uid. Without `_L` or `_R`, both sides. |
| `depth` | required | The furthest the skin goes in, up to 0.4 of how thick the body is there. |
| `mask`, `frame`, `radius` | the whole trunk | Which skin, as in [sculpting](sculpting.md). |
| `protect` | none | Skin over bone that stays firm, such as a shoulder blade. What one area protects is firm for all of them. |
| `falloff` | six voxels, or twice the depth | How far the softness fades out. |
| `bulge` | 1 | How much of what is pressed in comes out beside it. 0 is none. |
| `spread` | twice the `edge` | How far away it comes out: most of it nearer than this. |
| `ease` | 0.07 | Seconds before it is touched that a dent may begin, so that it doesn't jump on. |
| `release` | 0.1 | Seconds in which most of a dent fills again. With both at 0 it follows the limb exactly. |
| `edge` | 3 times `depth`, or 0.4 of how thick the body is if that is less | How far beyond the limb the skin is drawn in with it. Smaller is a sharper dent, down to 0.75 times the `depth`. |
| `shapes` | 24 | The most shapes it may have in the file, for all clips together. |
| `pair` | false | Adds the mirrored side of the mask. |
| `physical` | none | Optional prescribed-pressure material, below. |
| `materials` | none | Optional named masked static pressure limits within this same contact. |

## Prescribed-pressure material

Use this optional layer on a `soft` area whose normal load is known or estimated by the
author. It is independent of the visual [material](material.md). It uses the existing
contact patch, fades, protections, bulge redistribution and baked morphs. It does not
calculate a load from an intersection or the mass of a limb.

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
| `preset` | `rigid`, `soft`, `elastic`, or `custom` |
| `pressurePa` | Required prescribed compressive pressure in pascals (N/m²), 0 or more |
| `modulusPa` | Compressive modulus in pascals, positive; required for custom (or omit preset) |
| `thickness` | Required positive thickness of the compressible layer, in recipe length units; scales with the model |
| `maxStrain` | Allowed compression as a fraction of layer thickness, from 0 to 0.4 |
| `viscosityPaS` | Optional positive viscosity in pascal-seconds, for causal loading/recovery below |

The illustrative presets are engineering starting values, **not measured tissue data**:

| Preset | Modulus (Pa) | Max strain |
| --- | ---: | ---: |
| `rigid` | 1,000,000,000 | 0.001 |
| `soft` | 100,000 | 0.30 |
| `elastic` | 1,000,000 | 0.15 |
| `custom` | supplied | 0.40 |

Override either modulus or maximum strain on any preset. Under a normal pressure
`p`, the linear compression allowance is `thickness × min(p / modulusPa, maxStrain)`.
For example, 20 kPa on the 0.2-unit layer above allows 0.04 units of compression;
the same pressure on the rigid preset allows only 0.000004 units. At 0.5 m/unit
the former limit is 0.02 m. The actual depression can be smaller: a contact must
press the skin in, the geometry's `depth` and local thickness bounds still apply,
and protected or fading parts give less. Zero pressure allows no depression.

A region or spatial mask assigns the material only to this contact area. Where
several soft areas overlap, the most restrictive prescribed material limit wins in
the assigned patch, fading out with its mask; the other areas cannot silently add
compression past it in the dense soft skin’s rest-normal coordinates. If overlapping
morphs need to be scaled down, the material-aware fit reuses the same shapes
within the existing caps instead of suppressing unrelated parts of the dent.
Pads, authored shapes and
other deformation layers are separate; as always, inspect the actual posed LODs. Ordinary areas with no physical field retain their existing
geometric/artist-controlled behavior. The build report lists the input, chosen
strain, analytic allowance and maximum resolved inward allowance; with export
scale it gives thickness and compression in metres too. Clip reports retain that
input and measured deformation/residual contact. A contact that cannot fit remains
a contact diagnostic, not a reason to silently raise pressure.

This is a **one-way quasi-static compression cap** on the geometric contact solver,
not a force solver or dynamic tissue simulation. It assumes an authored normal
pressure over the patch, does not compute the contact area/load, and does not
apply an equal and opposite force to the pressing bone. Recovery and bulge remain
the existing editable geometric approximations. Local shear, bending, muscle
activation, material density and dynamic force coupling are not inferred.
Without `physical`, nothing about a build changes.

#### Local pressure limits in one contact

Use one broad soft area when the same limb presses skin with different local
materials. Its optional `materials` map assigns pressure limits, not more dents:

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

Each assignment uses the same static `physical` fields, the parent frame and
radius, and optionally its own `falloff` (otherwise inherited). Only skin capable
of moving in the operation receives these caps. A mask fades from its pressure
limit toward the geometric allowance; the most restrictive shared limit wins
at each covered point, regardless of map order. Existing shared skin caps also
apply where a different contact overlaps this skin. A local limit creates no
extra morph target or separate dent; the original operation still measures the
finished contact, with named material coverage and pressure limits in the build
report. A zero-pressure assignment permits no displacement at full coverage.
This is static prescribed-pressure response, not a new load solver. If a local
assignment covers no moving skin, its coverage is zero in the report. Local
viscosity and local assignments under a homogeneous viscous operation are not
yet supported: use a homogeneous causal material or static local assignments.
Distinct contact areas remain distinct.

## Causal loading and recovery

Add `"viscosityPaS": 20000` inside the physical object to give the patch
retardation time `viscosityPaS / modulusPa` in seconds. For the 100 kPa
modulus of the soft preset this is 0.2 s. Under steady prescribed loading,
a free Kelvin–Voigt response reaches about 63% of its pressure allowance
after one retardation time, unless the required dent is reached sooner.
After unloading it has about 37% of its old depth left after the same time. A long pressure gives more time to yield than a fleeting touch.

This optional timing replaces the geometric `ease` and `release` (omit both
when giving viscosity). Under contact the free response approaches the local
material compression allowance; the spatially smoothed required dent is a
unilateral stop. The skin stops at a shallow contact as soon as it reaches it,
rather than approaching the shallow depth asymptotically. Skin that is already
deeper than the contact needs unloads and recovers until it reaches the stop.
With no contact it recovers toward zero. For a fixed required depth `d` smaller
than the free allowance `D`, the filling time from unloaded is
`-retardationSeconds × ln(1 - d/D)`. Larger prescribed pressure can therefore
fill a shallow contact sooner, while a deeper contact can remain unresolved.

For a fixed stop and allowance, the projected exponential step is analytic.
Moving stops and allowances are interpolated between clip keys and resolved
with bounded substeps (up to 480 per second, at most 128 per interval); the
response is projected between free loading and free recovery at each substep.
At each key it stays within the current remaining material/geometry bounds.
The usual swelling is based on the actual resulting depression. A loop solves
the repeating state by a bounded monotone period-map root solve, rather than an
arbitrary number of warm-up cycles; a one-shot begins unloaded and is not
automatically lengthened to settle. A one-shot drawn with a pressing part
already in contact can therefore begin without a dent. This is a stated
assumption, not inferred history.

The clip's `creep` row gives the retardation time, largest moving-stop substep, initial assumption, raw
start/end depth, final contact stop depth, largest lag, retained depression
and safe-cap projection (each with time). A loop also gives its pre-morph
response seam difference, period residual, final root error bound in recipe
units and maximum root-solve passes. `realizedPeakStartUnits`
and `realizedPeakEndUnits` are the peak depressions with the saved shapes and
pads. Existing `off`, `stillIn`, and shape-limit fields remain visible: a
slow-yielding layer may leave *more* penetration during loading. The actual
pressing limb does not move in response, no tension or reaction forces are
computed, and tightening contact with `motion clear` is still a separate
choice. This approximates the time-dependent response to prescribed pressure with a geometric
stop, not true coupled tissue stress dynamics. The contact target is sampled at
clip keys; raise `motion.fps` to compare fast changes between keys. Inspect the
actual saved GLB, especially LODs and midpoints.

When viscosity is absent, the original geometric timing remains in place,
including for a material's non-time-dependent compression.

## Read the result

Each clip in the report has a `soft` row for each area. It is measured last, with every area and pad on:

- **`pressed`** and `time`: the furthest that any of its skin goes in, and when.
- **`touches`**: the share of the keys at which something presses.
- **`volume`**: what the dent takes `in` and what comes `out` beside it, in cubic recipe units, measured on the closed skin at `time`. A pad's volume isn't in it.
  `noRoomFor` is what found no free skin to go to.
- **`off`**: how far the shapes in the file are from the dents that were worked out, at `most` and on `mean` over the skin that moves,
  and when. `ranOut` says that it needed more `shapes` than it may have. `check` warns of that.
- **`noDent`**: each limb that touches the skin where no dent shows at any time in the clip. A limb that isn't listed can still
  have moments without one, or lie in a dent that another limb makes. `because` is `firm` for
  skin that is protected or outside the area, `pressureLimit` for insufficient prescribed material compression, and `small` for a touch that is slight or right beside the limb's own joint. It isn't
  always a fault. Raising `depth` won't change it. Run [`motion touch`](touch.md) to see how deep the limb goes.
- **`stillIn`**: how deep a limb still is `by`, when, and which, if it is over a tenth of the `depth`. It is measured as
  [`motion touch`](touch.md) does, at the moments that look worst and between the keys. `asBuilt` is how deep it is in the pose as
  built, and `doubt` says why the depth is only an estimate. `check` warns of it. If a prescribed-pressure material limits the patch, check that the stated load and material are appropriate instead. Otherwise, raise `depth`, or let
  [`motion clear`](clear.md) turn the limb away by the rest. With `pressed` at 0 the skin doesn't give way at all: the limb is right
  under it, goes in only beside its own joint, or the material allows no visible compression (possibly because its viscous response is slow). More `depth` won't help, so clear it first or change the motion. `on` is `clay`: it is measured on the full skin. For the detail levels of a finished file, run
  [`motion touch`](touch.md) on the GLB.

The build report has `soft` too: the `area` that gives, and `thin` for the share of it where the body is too thin for the whole
`depth`.

## Limits

- The default is a likeness of flesh, not a simulation. The volume is kept to about a tenth where there is room, and nothing is stiff or slow but for `release`. The optional prescribed-pressure material above limits compression, but does not simulate dynamics.
- Skin gives and swells less and less towards the limb's own joint, since there the two are one skin. A deep crease at a hip or an armpit
  needs [`motion mend`](mend.md).
- Watch the hip or shoulder first. If the limb folds part of the way along instead of turning at its root, soft skin can't hide it.
  Draw the first bone's weights with `render RECIPE --bone NAME`: they should be full from just past the joint. If they aren't, lower
  `clay.weightFalloff`, or [paint](rig-controls.md) them, and put the joint deeper with `mount.depth`.
- The limb doesn't change shape. Give the limb a `soft` area of its own if it is soft too, with a mask on the limb.
- What goes into the skin in the pose as built stays there. Only what goes deeper than that is given way to. A limb that has gone
  right under the skin, by more than the `depth`, is left alone too.
- Areas may overlap. They are worked out in the order they are written, and together go no deeper than the deepest of them.
- It comes after glides, links, shapes that follow a bend and loose skin, and before pads. A dent under a root that
  [glides](glides.md) goes from under it, and `check` says so with `skinMovedAfter`. Protect the skin there.
- A place that is pressed from two sides at once goes in for both, as far as `depth` allows.

## In the exported file

The dents are a few morph targets, `soft_NAME_1` and on, with their weights baked in each clip. They are
picked from the clips so that no place is off by more than about a twentieth of the `depth`, unless that takes more than
`shapes`. However few there are, they never go in further than the `depth`, at the keys or between them. The skin of the body has to
be clay. An engine that changes the pose at run time gets no new dents.

Each target adds to the size of the file and to the work of the GPU. A limb that sweeps over the skin needs more than one that
comes to rest on it.
