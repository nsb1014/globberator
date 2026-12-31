# Measure a reference silhouette

One clean PNG/view; no physical scale.
```sh
globberator reference measure --spec work/side.json
```
```json
{"image":"side.png","view":"side","landmarks":{"a":[0,0],"b":[10,0],"c":[0,5]},"baseline":["a","b"],"ratios":{"height":["a","c"]}}
```
Required image (relative to spec), view. Pixel top-left X right/Y down;
ratio straight-line distance/baseline (.5); oblique foreshortens. [Calibrated](reference-compare.md).

## Orientation and mask

Rest ortho (right,down): side(−Z,−Y), front(+X,−Y), top(+X,+Z); nose side left/top down.
`flipX:true` right-facing side reverses columns, not landmarks/bounds.
Rear visual only: `globberator render RECIPE --views rear --out views`.
`mask.mode`: alpha (opacity≥), dark (weighted gray<), light(≥); `threshold`
0–255 default128; dark/light skip fully transparent. Omit mask: alpha if any
opacity<128, else dark. Empty/solid error; PNG decoded≤128MiB.

## Interpret the result

bounds L,T,R,B (R/B exclusive), foregroundPixels/warnings/ratios (name→number).
profile 64 alternating top/bottom offsets, 32 equal-width vertical tight-box strips; (pixelY−top)/width;
empty [-1,-1]. Aspect retained, padding/translation/uniform scale ignored;
strip hides holes/seams/overlaps.

## Validate a recipe

Rest profiles/pinned view/profile, metric silhouette target0:
[anatomy](anatomy.md#pin-a-measurement), [fields/score](anatomy.md#measurements).
Matching occupied strips .02=2% width mean boundary error.
