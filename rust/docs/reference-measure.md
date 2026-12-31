# Measure a reference silhouette

Measure one clean PNG per view. Physical scale is not required.

```sh
globberator reference measure --spec work/side.json
```
```json
{"image":"side.png","view":"side","landmarks":{"a":[0,0],"b":[10,0],"c":[0,5]},"baseline":["a","b"],"ratios":{"height":["a","c"]}}
```

Only `image` (relative to the spec) and `view` are required.
Pixels start at top left, with X right and Y down. A ratio is straight-line
distance divided by baseline length (.5 in the example). Oblique views
foreshorten spans. See [calibrated comparison](reference-compare.md).

## Orientation and mask

Orthographic rest cameras:

| View | Image right | Image down |
| --- | --- | --- |
| side | −Z | −Y |
| front | +X | −Y |
| top | +X | +Z |

The nose points left in side view and down in top view.
For a right-facing side image, `flipX:true` reverses profile columns, not
landmarks or bounds. Rear views are visual only:
`globberator render RECIPE --views rear --out views`.

`mask.mode` selects foreground: alpha at or above the opacity threshold,
dark below the weighted grayscale threshold, or light at or above it.
`threshold` ranges from 0 to 255, with default 128. Dark and light skip
fully transparent pixels. Omitting the mask selects alpha if any pixel
has opacity below 128, otherwise dark. Empty or solid masks are errors.
The decoded PNG limit is 128 MiB.

## Interpret the result

`bounds` gives left, top, right and bottom pixel edges (right and bottom
exclusive). `foregroundPixels` and `warnings` are reported; `ratios` maps
names to numbers.
`profile` has 64 alternating top and bottom offsets in 32 equal-width
vertical strips of the tight box. Each offset is (pixelY − top) / width;
an empty strip is [-1,-1]. It preserves aspect ratio and ignores padding,
translation and uniform scale. Holes, seams and overlaps within a strip
are invisible.

## Validate a recipe

Use the measured view and profile in a rest-profile check with
`metric: "silhouette"` and target 0. See [anatomy](anatomy.md#pin-a-measurement)
and its [fields and score](anatomy.md#measurements).
For matching occupied strips, .02 means a mean boundary error of 2% of width.
