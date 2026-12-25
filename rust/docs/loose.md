# Loose skin

Mark an area of skin as loose and a spring moves it in every clip. It lags when the body
speeds up, goes on when it stops, hangs the other way when the body turns over, and stays
out of the rest of the body. Use it for bellies, dewlaps, jowls, throat skin and udders.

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

- **`mask`, `frame`, `radius` and `protect`** work as in [sculpting](sculpting.md). The skin inside
  the mask is fully loose, so the mask has to touch it.
- **`falloff`** is how far the looseness fades out. It is measured along the skin, so a leg beside
  a belly stays firm. Wider looks softer.
- **An area is one patch.** If the mask covers several, the largest is used.
- **`host`** is the bone it hangs on. A `frame` already says so.
- **`"pair": true`** adds the mirrored side.

Plates, scales and other stiff pieces ride along whole when they are seated on the loose skin.
One that stands more than three voxels off it, or belongs to a part with its own bone,
stays with its host. A thin sheet follows only where it
shares its bones with the loose skin.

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

One area swings as one piece. On a long body, list the bones it runs along, and it becomes a row of
patches that pull on their neighbours. A jolt at one end then travels to the other and dies away.

```json
"blubber": {"along": ["pelvis", "waist", "chest"], "links": 5, "mask": {"region": "body"},
            "freq": 2, "damping": 0.2}
```

| Setting | Default | What it does |
| --- | --- | --- |
| `along` | none | The bones it runs along, in order. They replace `host`. |
| `links` | 5 | Patches, 2 to 12, evenly spaced from the first bone to the last. |
| `speed` | the whole length in one swing | How fast a wave runs, in recipe units per second. Slower lets the patches swing on their own. |

- **The mask has to cover skin beside every bone in `along`.**
- **Only motion makes a wave.** If the whole body moves as one, all the patches swing together. A landing
  chest, a kick or a bending spine starts a wave there.
- **`max`** is at most 0.6 of the distance between patches, so neighbours don't fold the skin between them.
- **Each patch has its own row** in the report, `blubber_1` and on. Their `time`s show the wave passing.
- **A held patch passes nothing on.** With a [`hold`](holds.md) on `bone:loose_blubber_3`, its neighbours swing
  against skin that is still.
- **A very fast wave over close patches is refused** before it is worked out. The error gives a `speed` that fits.
- A flat, heavy belly also needs a [pad](pads.md), and one that a limb presses needs [soft skin](soft.md).

## Read the result

Each clip in the report has a `loose` row per area:

- **`moves`** and `time`: the furthest it went, and when.
- **`atLimit`**: the share of the clip spent at `max`. If it is large, raise `freq` or widen the falloff.
- **`pushedOut`**: the share of the clip where another part of the body pushed it back.
- **`stillInside`**: how far the skin was left in another part, past the voxel it is allowed, and
  when. No position within `max` kept it clear, so change `max`, the pose or the parts.
- **`held`**: when a `hold` gripped the area.
- **`stillMoving`**: a clip that doesn't loop ended before the skin settled. Make the clip longer.

The report's own `loose` list names the parts each area took skin from. If one shouldn't be
there, add it to `protect`.

A loop repeats cleanly. A clip that plays once starts at rest and settles after the body stops.
A [`hold`](holds.md) can grip `bone:loose_NAME`, as a hand pressed to a belly does. The
skin comes to rest for the grip and swings on after it.

Moving `bone:loose_NAME.translation` in a clip moves the place the spring pulls toward. The bone
holds only half of the skin's weight and moves twice as far, so the area still bends with the body.

## Ears and other hanging parts

A `prims` part or a limb with a `dynamics` object swings bone by bone. Parts that set it
themselves also swing in clips that play once, and their skin is kept out of the body. In
those clips the report's `secondary` row has `stillMovingDeg` if the part was cut off mid-swing.
In every clip it has `stillInside` if the part was left in the body, which can happen as
several bones bend at once or reach `maxDeg`.
Tails follow through in loops by default. Give one a `dynamics` object to get the rest.

To make its real weight show in one clip, use [`motion swing`](swing.md).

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
