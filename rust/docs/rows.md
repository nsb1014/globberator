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

Pieces in a row can still cut through each other. Look at a close-up before you
accept them.
