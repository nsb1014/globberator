# Measure a reference silhouette

Get ratios/profile from one clean PNG per view, without physical scale.
Mask out floor shadows, captions and other subjects. For calibrated comparisons:
[reference compare](reference-compare.md).

```sh
globberator reference measure --spec work/side.json
```

```json
{
  "image": "side.png", "view": "side",
  "mask": {"mode": "alpha", "threshold": 128},
  "landmarks": {"shoulder": [180, 140], "rump": [540, 140],
                "withers": [180, 80], "floor": [180, 350]},
  "baseline": ["shoulder", "rump"],
  "ratios": {"withers_height": ["withers", "floor"]}
}
```

Only `image` (relative to spec) and `view` are required. Pixels start at
top-left, X right, Y down. Ratio = straight-line distance / baseline length
(example 270/360 = 0.75). Match model endpoints/baseline; oblique views
foreshorten spans.

## Orientation and mask

Match rest pose and orthographic inspection cameras:

| View | Image right | Image down |
| --- | --- | --- |
| side | −Z | −Y |
| front | +X | −Y |
| top | +X | +Z |

Nose left in side, down in top. Right-facing side: `"flipX": true` reverses
profile columns, not landmark pixels/bounds. No numerical rear measurement:
`globberator render RECIPE --views rear --out views`.

Threshold 0–255 (default 128): `alpha` opacity ≥ threshold; `dark` weighted
grayscale < threshold; `light` ≥ threshold. Dark/light ignore fully transparent
pixels. Omitted `mask`: alpha if any opacity <128, else dark. Empty or solid
foreground is an error. PNG decoded limit 128 MiB.

## Interpret the result

`bounds`: left, top, right, bottom pixel edges (right/bottom exclusive).
`foregroundPixels`, `warnings`, `ratios` (name → number).
`profile`: 64 values, alternating top/bottom envelope offsets in 32 equal-width
vertical strips across tight bounds; offsets down from box top / box width;
empty strip `[-1, -1]`. The projected-mesh profile preserves aspect ratio,
ignores padding/translation/uniform scale, and cannot see holes, seams or
overlaps within a strip. Compare complementary views.

## Validate a recipe

`globberator anatomy validate RECIPE --views side,front,top` gives rest
profiles. For pinned [anatomy](anatomy.md) checks, copy measured `view`,
`profile`; set `metric: "silhouette"`, unique `name`, image/annotation
`source`, `confidence: "measured"` or `"estimated"`, `target: 0`,
positive uncertainty-appropriate `tolerance`; `required: false` is advisory.
Score = mean absolute error over 64 offsets (one-sided occupied strip = 1
per offset; matching occupied strips: 0.02 = 2% of width average boundary
difference). Keep the original target across edits.
