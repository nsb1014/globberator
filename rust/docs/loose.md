# Loose skin

Loose skin = secondary spring patch (belly, dewlap, jowl, udder) driven by authored body motion/orientation, with sampled collision limits.

```json
"loose": {
  "belly": {"frame": {"station": "mid"}, "mask": {"sphere": [0, -0.12, 0]},
            "radius": 0.05, "falloff": 0.14, "freq": 2.5, "damping": 0.25},
  "jowl": {"pair": true, "host": "head", "mask": {"sphere": [0.05, 1.02, 0.4]}, "falloff": 0.05}
}
```

Long hanging parts (ear/trunk/wattle): use `chain` + [`dynamics`](#ears-and-other-hanging-parts).

## Choose the area

Use [sculpt masks](sculpting.md): `mask`, `frame`, `radius`, `protect`. The mask must touch skin; only the largest connected patch is used. `falloff` fades looseness by distance along skin (not through air), `host` names the bone unless implied by `frame`, and `pair: true` mirrors the patch.

Seated rigid pieces ride along whole, except pieces more than three voxels away or with their own bone. Sheets follow only where they share bones.

## Set how it swings

| Setting | Default | What it does |
| --- | --- | --- |
| `freq` | 3 | Swings per second. Heavier material is slower. |
| `damping` | 0.3 | How fast the swing dies. At 1 it returns without passing its rest. |
| `inertia` | 1 | How hard the body's motion throws it. |
| `gravity` | 1 | How much it hangs when the body turns. The rest pose already hangs. |
| `max` | half the falloff | The furthest the skin moves, up to 0.6 of the falloff. Past that, the skin would fold. |

Defaults illustrative, not measured. `inertia`/`gravity` physical at 1; scale matters, smaller animals need higher `freq`.

## Let a wave run through it

Linked patches propagate a local jolt; one patch moves as one piece.

```json
"blubber": {"along": ["pelvis", "waist", "chest"], "links": 5, "mask": {"region": "body"},
            "freq": 2, "damping": 0.2}
```

| Setting | Default | What it does |
| --- | --- | --- |
| `along` | none | The bones it runs along, in order. They replace `host`. |
| `links` | 5 | Patches, 2 to 12, evenly spaced from the first bone to the last. |
| `speed` | the whole length in one swing | How fast a wave runs, in recipe units per second. Slower lets the patches swing on their own. |

- Mask skin beside every `along` bone. Uniform body movement moves patches together; local motion makes waves.
- `max` ≤ 0.6 of patch spacing. Excess wave speed is refused with a usable speed in the error.
- Each patch reports separately (`blubber_1`, etc.); their times show propagation. A [held](holds.md) patch (e.g. `bone:loose_blubber_3`) stops transmission.
- Ground compression uses [pads](pads.md); limb compression uses [soft](soft.md).

## Read the result

Each clip's `loose` rows report:

| Field | Meaning |
| --- | --- |
| `moves`, `time` | Maximum movement and time. |
| `atLimit` | Clip share at `max`; consider higher frequency or wider falloff. |
| `pushedOut` | Clip share where other parts pushed it back. |
| `stillInside` | Residual overlap beyond allowed voxel, with time; no clear position within range. Revise pose/range. |
| `held` | Grip interval. |
| `stillMoving` | Nonloop ended before it settled; extend duration. |

Build `loose` lists affected parts (`protect` excludes unwanted). Loops repeat; one-shots start at rest and settle after motion. Hold `bone:loose_NAME` stops motion during grip; `.translation` shifts spring rest target (half skin weight, twice travel).

## Ears and other hanging parts

`prims` part/limb with explicit `dynamics` swings bone-by-bone, incl. one-shots. `secondary.stillMovingDeg`: end motion; `stillInside`: residual overlap incl. combined bends/`maxDeg`. Clip names never add springs.

Skinned membrane/cape: bone tracks/rails; localized secondary motion: loose patches; selected physics bake: [motion swing](swing.md). No general cloth solver.

## Limits

- Without [`along`](#let-a-wave-run-through-it) one lump. Neither folds; use a bend-following [shape](shapes.md).
- Contact is tested on a sample of the moving skin at every frame. It allows one voxel more
  than the pose itself. An area sees the clip's [shapes](shapes.md), a swinging part
  sees neither those nor a clip's scale. Two loose areas don't push each other.
- Skin of the same part is not tested, so a very loose dewlap can cross the chest it grows from.

## In the exported file

Baked ordinary bones `loose_NAME` or `loose_NAME_1`, etc., on every LOD. Runtime jiggle physics may drive them instead.
