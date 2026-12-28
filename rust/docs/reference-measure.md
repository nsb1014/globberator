# Measure a reference silhouette

Get ratios and an outline profile from a single clean PNG. No physical scale
is required. Exclude floor shadows, captions and other subjects from the mask;
measure each view separately. For calibrated whole-view comparison, use
[reference compare](reference-compare.md).

```sh
globberator reference measure --spec work/side.json
```

Replace these coordinates with measurements from your left-facing subject:

```json
{
  "image": "side.png",
  "view": "side",
  "mask": {"mode": "alpha", "threshold": 128},
  "landmarks": {
    "shoulder": [180, 140],
    "rump": [540, 140],
    "withers": [180, 80],
    "floor": [180, 350]
  },
  "baseline": ["shoulder", "rump"],
  "ratios": {"withers_height": ["withers", "floor"]}
}
```

Only `image` (relative to spec) and `view` are required. Landmark pixels
start at the PNG's top left, X right, Y down. Each ratio is straight-line
distance divided by baseline length: here 270/360 = 0.75. Match model
endpoints and baseline; an oblique view can foreshorten spans.

## Orientation and mask

For comparable profiles, match the rest pose and orthographic inspection
cameras:

| View | Image right | Image down |
| --- | --- | --- |
| side | −Z | −Y |
| front | +X | −Y |
| top | +X | +Z |

The nose points left in side view, down in top view. For a right-facing
side image, `"flipX": true` reverses profile columns, not landmark pixels
or bounds. Rear numerical measurement isn't supported; use visual
`globberator render RECIPE --views rear --out views`.

Thresholds are 0–255 (default 128). `alpha` selects opacity at or above it;
`dark` selects weighted grayscale below it, `light` at or above it.
Dark/light ignore fully transparent pixels. Omitting `mask` uses alpha
if any pixel's opacity is below 128, otherwise dark. Empty or solid
foreground masks are errors. PNG limit: 128 MiB decoded.

## Interpret the result

Inspect `bounds`, `foregroundPixels` and `warnings`. Bounds are left,
top, right, bottom pixel edges (right/bottom exclusive); `ratios` maps names
to numbers. The 64-value `profile` alternates top and bottom envelope
offsets in 32 equal-width vertical strips across the tight box. Offsets
measure down from box top, divided by box width; empty strips are
`[-1, -1]`.

The same projected-mesh profile preserves aspect ratio but ignores
padding, translation and uniform scaling. Holes, seams and overlaps
inside a strip are invisible; compare complementary views before editing.

## Validate a recipe

Use `globberator anatomy validate RECIPE --views side,front,top` for rest
profiles. For a pinned [anatomy check](anatomy.md), copy the measured
`view` and `profile`, use `metric: "silhouette"`, unique `name`,
image/annotation `source`, `confidence: "measured"` or `"estimated"`,
`target: 0` and a positive `tolerance` suited to uncertainty. Set
`required: false` for advisory. The score is mean absolute error over 64
offsets. A strip occupied in only one silhouette contributes 1 for each
of its two offsets. For matching occupied strips, 0.02 means an average
boundary difference of 2% of subject width.
Keep the original target across edits.
