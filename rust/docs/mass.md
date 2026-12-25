# Weigh the body

`rig mass` says what each bone's part of the body weighs, where it balances and how hard it is to turn. Use it to see whether a pose
can stand, which joints carry the most, and whether a head or a tail is too heavy for what holds it.

```sh
globberator rig mass RECIPE
```

| Field | What it is |
| --- | --- |
| `kg` | The weight of the bone's own part, and at the top of all of them |
| `withAllBelowKg` | The same with everything that hangs on the bone |
| `centre` | Where it balances, in recipe units with the feet on the ground |
| `inertia` | How hard it is to turn about its centre, in kg·m²: xx, yy, zz, xy, yz, zx |
| `volumeM3`, `density` | How big the part is, and what it was taken to weigh |
| `weightTurnsNm` | How hard the weight of all below the joint turns it, in newton metres, if nothing else holds that up |

It measures the rest pose. A creature that stands still needs its `centre` above the area between its feet. In a leg on the ground,
the weight comes from above instead, so read `weightTurnsNm` for what hangs or sticks out: a raised arm, a neck, a tail.

It is an estimate. `spread` says how far two halves of the measurement differ on a part. If it is above about 0.05, as on something very
thin, run it again with `--columns 480`. `weighNothing` lists bones with no closed skin of their own.

`weightTurnsNm` is a size, without a direction. For a clip, [`motion balance`](balance.md) says what each joint and foot carries, and whether the
stance holds.

## Say what it is made of

Everything weighs as much as water, 1000 kg for each cubic metre, which is close for most bodies. Change that for the whole creature or
for some of it:

```json
"physics": {"density": 1000, "parts": [{"on": "tail", "density": 700}, {"on": "head", "mass": 4}]}
```

- **`on`** is a bone or a limb. Without `_L` or `_R` it means both sides.
- **`density`** is in kg for each cubic metre. Bone is about 1900, fat 900, and feathers with the air between them far less.
- **`mass`** is in kg, for all that `on` names together.

Size matters more than either: twice the size is eight times the weight. Set it with `"scale": {"metersPerUnit": 0.5}`. Without it a
unit is a metre.

It changes nothing in the built file. [`motion swing`](swing.md) uses it to make a part swing with its weight.

## What it counts

- The inside of every closed skin: clay, plates, eyes and separate objects. Where two overlap, the space counts once.
- Skin that isn't closed isn't counted. It is listed under `notCounted` with its area.
- Where several skins share the points of an edge and nothing says which belong together, the weight is a guess. The bones are listed
  under `unreliable`, with a place to look. Skins that only touch are fine.
- Skin that bends with two bones is shared between them, as it is when it bends.
- Everything is solid. For hollow bones, lungs or a shell, give that part a lower `density`.
