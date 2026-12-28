# Loose skin

Declare a loose skin patch for secondary spring motion (belly, dewlap, jowl, udder) driven by the authored body's motion and orientation, with sampled collision limits.

```json
"loose": {
  "belly": {"frame": {"station": "mid"}, "mask": {"sphere": [0, -0.12, 0]},
            "radius": 0.05, "falloff": 0.14, "freq": 2.5, "damping": 0.25},
  "jowl": {"pair": true, "host": "head", "mask": {"sphere": [0.05, 1.02, 0.4]}, "falloff": 0.05}
}
```

For something long that swings from one end, such as an ear, a trunk or a wattle, use a part
with a `chain` and [`dynamics`](#ears-and-other-hanging-parts) instead.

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

The defaults are a starting point, not measurements of any animal. `inertia` and `gravity`
are physical at 1, so the recipe's `scale` matters: small animals
need a higher `freq`.

## Let a wave run through it

Link patches along a body to propagate a local jolt; a single patch moves as one piece.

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

The build's `loose` list names affected parts; exclude unwanted parts with `protect`. Loops repeat; one-shots start at rest and settle after motion stops. A hold on `bone:loose_NAME` stops motion during grip. Key `bone:loose_NAME.translation` to shift the spring rest target; the bone has half skin weight and travels twice as far.

## Ears and other hanging parts

A `prims` part or limb with explicit `dynamics` swings bone by bone, including in one-shot clips. `secondary.stillMovingDeg` reports motion at the end; `stillInside` reports residual body overlap, including when multiple bones bend or reach `maxDeg`. A direct-rest clip has no automatic spring merely because it is named walk, idle or another action.

Use authored bone tracks/rails for motion of a skinned membrane or cape, loose patches for localized secondary motion, or [motion swing](swing.md) to bake selected physics-assisted movement. None is a general cloth solver.

## Limits

- Without [`along`](#let-a-wave-run-through-it), an area moves as one lump. Neither kind folds. For that, let a
  [shape](shapes.md) follow the bend.
- Contact is tested on a sample of the moving skin at every frame. It allows one voxel more
  than the pose itself. An area sees the clip's [shapes](shapes.md), a swinging part
  sees neither those nor a clip's scale. Two loose areas don't push each other.
- Skin of the same part is not tested, so a very loose dewlap can cross the chest it grows from.

## In the exported file

Each area is an ordinary bone, `loose_NAME`, or a row of them, `loose_NAME_1` and on, with baked keys, on every detail level. An engine
that has its own jiggle physics can drive that bone instead.
