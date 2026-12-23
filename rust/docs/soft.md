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
| `protect` | none | Skin over bone that stays firm, such as a shoulder blade. |
| `falloff` | six voxels, or twice the depth | How far the softness fades out. |
| `bulge` | 1 | How much of what is pressed in comes out beside it. 0 is none. |
| `spread` | twice the `edge` | How far away it comes out: most of it nearer than this. |
| `release` | 0.1 | Seconds in which most of a dent fills again. 0 follows the limb exactly. |
| `edge` | 1.5 times `depth` | How far beyond the limb the skin is drawn in with it. Smaller is a sharper dent, down to 0.75 times the `depth`. |
| `pair` | false | Adds the mirrored side of the mask. |

## Read the result

Each clip in the report has a `soft` row for each area:

- **`pressed`** and `time`: the furthest that any skin went in, and when.
- **`touches`**: the share of the keys at which something presses.
- **`volume`**: what the dent takes `in` and what comes `out` beside it, in cubic recipe units, measured on the closed skin at `time`.
  `noRoomFor` is what found no free skin to go to.
- **`stillIn`**: how far a limb still goes into the skin, when, and which, if it is over a tenth of the `depth`. `check` warns of it. Raise `depth`, or let
  [`motion clear`](clear.md) turn the limb away by the rest.

The build report has `soft` too: the `area` that gives, and `thin` for the share of it where the body is too thin for the whole
`depth`.

## Limits

- It is a likeness of flesh, not a simulation. The volume is kept to about a tenth where there is room, and nothing is stiff or slow but for `release`.
- Skin gives less and less towards the limb's own joint, since there the two are one skin. A deep crease at a hip or an armpit
  needs [`motion mend`](mend.md).
- The limb doesn't change shape. Give the limb a `soft` area of its own if it is soft too, with a mask on the limb.
- What goes into the skin in the pose as built is left as it is. So is a limb that has gone right under the skin, by more than the `depth`.
- It comes after glides, links, shapes that follow a bend and loose skin, and before pads.
- A place that is pressed from two sides at once goes in for both, as far as `depth` allows.

## In the exported file

The dents are a few morph targets, `soft_NAME_1` and on, at most 24 for each area, with their weights baked in each clip. They are
picked from the clips so that no place is off by more than about a twentieth of the `depth`, unless that takes more than
24. The skin of the body has to be clay. An engine that changes the pose at run time gets no new dents.
