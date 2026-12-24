# Hold on to something

`hold` is one of the [motion ops](motion-ops.md). It keeps a limb's end on a bar, a wall, another limb or anything else with a bone. It
runs after every other op and after springs, so nothing moves the grip afterward.

```json
"ops": [
  {"id": "bar", "op": "hold", "bone": "bar", "to": "scene", "end": 2},
  {"id": "left", "op": "hold", "limb": "arm_L", "to": "bone:bar", "end": 2, "turn": true},
  {"id": "grab", "op": "hold", "limb": "arm_R", "to": "bone:bar", "start": 0.6, "end": 1.6, "ramp": 0.2}
]
```

| Key | Meaning |
| --- | --- |
| `limb` or `bone` | A limb that turns its joints to keep its grip, or one bone carried rigidly, such as a prop. |
| `to` | `bone:NAME`, a limb key for that limb's end, `skin:PART` or `skin` for a [surface](#hold-onto-skin), or `scene` for a fixed place in the clip. |
| `at` | The place held, as a rest-frame point. Left out, it is wherever the grip is when the hold starts. Rows of `[time, x, y, z]` [slide](#slide-a-grip) it. |
| `point` | The gripping point on the limb's last bone or on the carried bone, as a rest-frame point. The default is that bone's own position, or a leg's sole when it holds skin. |
| `turn` | `true` keeps the end's direction on the thing held too, like a hand that can't roll on the bar. A carried bone always keeps it. |
| `gap` | With `skin`, how far out from the surface the grip stays, in recipe units. The default is 0. |

- **To hold a prop with both hands,** animate the prop and let the hands follow it. To
  have one hand lead, hold the prop to that hand and the other hand to the prop.
- **A prop** is a part with `"joint": true`, which gives it a bone of its own.
- **After a hold ends,** a limb or prop goes back to its own tracks. Use `ramp` to ease in
  and out. A carried prop doesn't stay where it was let go unless its own track puts
  it there.
- **Limbs never stretch.** Hinges stay within `bendLimits`. A grip more than 1% of the
  limb's length off is out of reach: a build lists it under `missedHolds`, and `check`
  fails its `holds` gate with the worst time. The grip is measured on the finished clip, at
  and between keys, with every bone and shape as exported. In the report, `firmAt` and `worstAt` are in seconds, even when the
  op's own times are phases of a base clip.
- **A hold that is never at full strength** (a `weight` under 1, or ramps that
  meet or leave only an instant between them) can't claim a grip. It is listed under `partialHolds` as not measured and fails nothing.
- **A clip has poses only on its keys,** 30 a second by default. A firm grip that starts or
  ends between two keys also takes the key on either side, so the hand can arrive or let
  go up to one key early or late. `firmKeys` lists the first and last key it is firm on, in
  seconds. Start and end on keys for exact timing.
- **In a looping clip,** a hold that runs to the end must also be there at the start,
  because the last pose is the first one.
- **Holds on holds** are solved in the order they depend on each other. Two that depend
  on each other at the same time are refused.
- On a clip that walks in place, `scene` moves along with the body.

- **Look at `holdGapsM` in the build output.** A hold with no `at` keeps whatever distance
  the hand starts with, so a hand that starts 10 cm from a bar stays 10 cm from it and
  still counts as held. `holdGapsM` gives that distance from skin to skin, in meters; 0
  means they touch or overlap. It is a number to read, not a check. A hold to `scene`,
  or to a bone with no skin of its own, has none.

## Hold onto skin

`bone:NAME` follows one bone. A back that bends, a belly that breathes or a cheek that fills
moves with several bones and with [shapes](shapes.md), so hold the skin itself:

```json
{"op": "hold", "limb": "hind_L", "to": "skin:log", "at": [0.1, 0.57, 0.68], "turn": true, "end": 2}
```

- **`skin:PART`** is the skin of one part or limb by its uid, with `_L` or `_R` for one of a pair.
  `skin:body` is the trunk, and `skin` is any skin that doesn't move with the limb.
- **The grip goes to the point of the skin nearest `at`,** at rest, and stays on that point. `at`
  only has to be close: `globberator surface` gives exact places. Without `at` it is the
  point nearest the grip when the hold starts, before any other hold moves it. If another
  hold brings that skin to the hand, give `at`.
- **Use `turn` for a foot,** so the sole tilts with the surface. Without it, the foot follows the leg.
- **`turn` and `gap` follow the skin itself,** also where a shape tilts it and no bone moves.
  `noClearSide` in the report gives a time when the skin was squeezed flat or inside out there,
  so the bones were used instead.
- **`rides`** in the report lists the bones that move that skin.
- **The grip goes along with a dent.** Where another limb presses [soft skin](soft.md), a [pad](pads.md) goes flat or a
  shape follows a bend, the clip is posed once more with that known. A limb that makes the dent itself isn't led by it, and
  `pressesIn` says how far it presses the skin in at that place.
- **A [copy](motion-controls.md) plays the grips of its source,** and is measured as itself. Skin gives way in seconds,
  so a copy that is much faster can miss a dent. If it does, give the hold a clip of its own. A copy that
  leaves out all of a firm grip doesn't list it. `unmeasured` says why a grip
  can't be measured, such as a mirror image of a body whose sides differ there.
- **`skinFollows`** in the report means that the skin still moves away, because the hold changes what moves it. Hold another place.
- [Loose skin](loose.md) is held still where it is gripped.

## Slide a grip

Give `at` rows of `[time, x, y, z]`, in the op's own time:

```json
{"op": "hold", "limb": "arm_L", "to": "skin:bar", "gap": 0.02, "end": 2,
 "at": [[0, 0.05, 0.55, 0.38], [0.8, 0.1, 0.55, 0.38], [2, 0.22, 0.55, 0.38]]}
```

- **It works with any `to`.** On skin, the grip stays on the surface between the rows. On a bone or the
  scene it goes from row to row in a smooth line.
- **It eases out of the first row and into the last,** and passes the others without stopping.
  `"ease": "linear"` keeps an even pace between rows.
- **With `turn`, or a carried bone,** the grip turns with the surface as it goes round it.
- **`jumps`** in the report gives a time when the nearest skin moved much further than the path did,
  as across a hollow or round a sharp edge. Add rows closer to the skin there.

A hold doesn't stop the hand from passing through what it holds, and it doesn't
close the fingers. Use `grip` or bone tracks for those.
