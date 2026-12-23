# Thin pieces and rows

Use a `plate` for anything thin and stiff, such as a scale, armor plate, fin,
spine or feather. Use a `row` to place many of any part from one entry.

```json
{"uid": "scale", "part": "prims", "orient": "flush", "mirror": true, "inset": 0.008,
 "mount": {"bind": ["neck", "tail", 0], "theta": 60},
 "params": {"pitch": -72, "shapes": [{"type": "plate", "length": 0.05, "width": 0.05, "cup": 40}]},
 "row": {"count": 18, "to": [
   {"t": 0.5, "params": {"shapes": [{"length": 0.13, "width": 0.13}]}},
   {"t": 1, "mount": {"bind": ["neck", "tail", 1]}, "params": {"shapes": [{"length": 0.04, "width": 0.04}]}}]}}
```

## Plates

A plate keeps its own surface, so it can be thinner than the clay grid allows. It
follows one bone and never bends.

| Field | Meaning |
| --- | --- |
| `length`, `width` | Along y and across x. Required |
| `thickness` | Along z. The default is 0.06 of the width |
| `outline` | Rows of `[along, share of the width]`, both from 0 to 1. The default is a blunt leaf. Add points for a smoother edge |
| `bend`, `cup` | Degrees that the length and width curl toward z, without stretching |
| `segments` | `[along, across]`, by default `[8, 4]`. Lower it for small pieces |
| `center`, `pitch`, `yaw`, `roll`, `tone`, `bone`, `hinge` | As on other shapes |

Add `"joint": true` to `params` to give the part one bone of its own, named after
the part. A clip can then turn it. Every joint adds to the export and to the time
`check` takes, so leave it off for pieces that only ride the body.

## Rows

The part as written is the first piece. `to` gives the last piece's numbers.
Anything you leave out stays the same. For a size that peaks along the way, give
`to` a list of stops with a `t` from 0 to 1. Each number moves in a straight line
between the stops that name it.

- **Along a limb,** change `at`. Each bone counts as an equal share, so on a limb
  of three bones the second runs from 0.33 to 0.67.
- **Along the body,** change the last number of `mount.bind`.
- **Around the body,** change `mount.theta`.

Only numbers can change, and the first piece must already have them. Write
`"yaw": 0` on the part before you change `yaw` along the row.

The recipe keeps one entry. The build makes ordinary parts named `scale_1`,
`scale_2` and so on, up to 200 a row. Use those names in clips, `on` and
`--views part:scale_4`. `--views part:scale` frames the whole row. In `connect`,
the row's name means all of its pieces.

## Make a row less even

Nature rarely spaces things evenly. Add these to the `row`:

```json
{"uid": "whisker", "part": "prims", "at": 0.2,
 "params": {"joint": true, "yaw": 0, "dynamics": {"freq": 3, "damping": 0.3}, "shapes": [{"type": "plate", "length": 0.12, "width": 0.004}]},
 "row": {"count": 12, "to": {"at": 0.8}, "seed": 2, "clump": {"size": 3, "by": 0.5},
         "vary": {"params": {"yaw": 9, "shapes": [{"length": 0.03}], "dynamics": {"freq": 0.8}}}}}
```

- **`vary`** is written like `to`. Each number is how far a piece's own may go either way, by chance. In a list,
  use 0 for what stays.
- **`clump`** draws the pieces together in groups of `size`. `by` is how far, from 0 to 0.9, default 0.5. Everything
  in `to` gathers: pieces of a group also come out closer in size, turn and `freq`. The groups stand apart only if
  `to` moves the pieces, with `at` or `mount`.
- **`seed`** picks another set. The same recipe always gives the same one.
- **To swing out of step,** give the pieces a joint and [`dynamics`](loose.md#ears-and-other-hanging-parts), and vary `freq`. If `to`
  gives the last piece another `freq`, the stiffer end answers a sudden move first. `freq` is how springy a piece is,
  not when it starts, so they only swing if something moves them. For an exact order, key the joints in a clip.
- Mirrored rows match left and right. For sides that differ, write two rows with `"mirror": false`.

## Seat them well

- Use `"orient": "flush"` for pieces that lie along the body. It follows the real
  slope of the clay. `surface` stands square to the trunk or bone, so pieces sink
  in where the body narrows.
- `inset` sinks the root so no gap shows. For a piece centered on a bone, set it to
  the limb's radius there.
- On a sloping trunk, `native` tilts with the trunk.
- Start a row where the limb has left the body. A piece wholly inside the model
  costs triangles nobody sees, so `build` and `check` list it under `buried`. It
  is a warning and never fails. A piece that comes out in a clip, such as a claw,
  isn't listed.

## Keep overlapping pieces in order

Feathers, scales and plates that overlap cut through each other unless you say
which lies on top. Add `layer` to the row:

```json
{"uid": "primary", "part": "prims", "row": {"count": 10, "to": {"at": 0.95}},
 "layer": {"next": "over"},
 "params": {"joint": true, "pitch": 90, "shapes": [{"type": "plate", "length": 0.4, "width": 0.06}]}}
```

| Field | Meaning |
| --- | --- |
| `next` | `"over"` puts each piece over the one before it. `"under"` puts it beneath. |
| `over` | The UID of a part, or a list of them, that this one lies on. |
| `gap` | The space left between two pieces, in model units. The default is a tenth of the clay voxel. |
| `tilt` | How far the row leans, from 0 to 60 degrees. It needs `next`. Leave it out and the least lean that stops the row piling up is worked out. |

- **"Over" on the body means further out.** It doesn't matter which way up the
  plate was laid. Elsewhere it is the side the plate faces.
- **At rest,** the row leans like roof tiles: about each piece's length when they
  lie side by side, or across it when each follows the last, like scales down a
  back. Whatever still touches is lifted.
- **In clips,** each piece needs its own bone, so set `joint: true`. Pieces that
  follow each other open about their roots, and others lift. They start to move
  about a tenth of a second early, so nothing jumps.
- **Pieces without a bone** are ordered at rest only.
- **A piece that a [hold](motion-ops.md#holds) grips stays put,** so the grip doesn't
  slip. So does one that carries the grip. The clip lists them under `held`, and
  what they cut is reported.
- **Only stiff pieces** can be layered: plates, or kept meshes that follow one bone.

`build` and `check` report each row under `layers`: its `tilt`, its `restLift` and
how many pairs are still `cutting`, with the `worst` clip, time and depth. Cuts
shallower than a quarter of a voxel are not counted. `steep` counts pairs that cross
at more than 60 degrees. Neither can lie on the other, so they have no depth and
aren't moved apart. Each clip lists how far the
row `opens` in degrees or `lifts`. A row that still cuts is a warning and never
fails. A large lift means the pieces are crowded, so use fewer, narrower or
flatter ones. Give each piece one plate. Put small covering feathers in a row of their
own with `over`, because plates stacked in one piece push the whole row apart.
