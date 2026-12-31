# Compare a version with its references

Calibrated orthographic rest views only: side, front, top. Rear:
`globberator render RECIPE --views rear --out views` (don't label rear as
front). Timed 2D/3D landmarks: [motion fit](motion-fit.md).

```sh
globberator reference render RECIPE.json --view side --scale 400 --out refs --id side
```

Writes silhouette/region labels and prints one source entry, not a manifest.
Save UTF-8 `refs/manifest.json`, replacing the entire quoted placeholder
with that JSON object. Rendered source isn't user-approved evidence by default.

```json
{"format": "globberator.references", "version": 1, "sources": ["REPLACE_WITH_RENDER_OUTPUT"]}
```

```sh
globberator reference lock refs/manifest.json --recipe RECIPE.json --out refs.lock.json
globberator reference compare CANDIDATE.json --lock refs.lock.json --out work/cmp
globberator reference compare NEXT.json --lock refs.lock.json --out work/cmp2 --against work/cmp/comparison.json
```

## The manifest

Complete example (supply PNGs/measurements; paths relative to manifest):

```json
{
  "format": "globberator.references", "version": 1,
  "brief": "a stocky clay lizard, head low",
  "design": {
    "proportions": {"body_depth": {"target": 0.3, "tolerance": 0.05, "required": true}},
    "assumptions": ["the tail is as long as the body; no reference shows it whole"],
    "limits": {"/spine/0/w": [0.12, 0.2]}
  },
  "sources": [
    {"id": "side", "role": "design", "approved": true, "provenance": "user sketch, 2026-12-01", "confidence": "measured",
     "image": "side.png", "camera": {"view": "side", "projection": "orthographic"}, "pose": "rest",
     "mask": {"mode": "alpha", "threshold": 128},
     "ignore": [{"rect": [30, 40, 70, 260], "note": "a post in front of the rump"}],
     "regions": {"image": "side_regions.png", "labels": {"eye": {"color": [90, 81, 160], "regions": ["eye_L"]}}},
     "landmarks": {
       "pelvis": {"at": [480, 150], "model": {"bone": "pelvis"}, "anchor": true},
       "chest": {"at": [80, 150], "model": {"bone": "chest"}, "anchor": true},
       "eye": {"at": [118, 118], "model": {"region": "eye_L"}},
       "hidden_toe": {"at": [300, 240], "model": {"bone": "toe_R"}, "visible": false}
     },
     "checks": [{"name": "side silhouette", "metric": "iou", "min": 0.94}]},
    {"id": "front", "role": "design", "approved": true, "holdout": true,
     "provenance": "user sketch", "confidence": "measured", "image": "front.png",
     "camera": {"view": "front", "projection": "orthographic"}, "pose": "rest",
     "calibration": {"scale": 400, "origin": [320, 400]}},
    {"id": "photo", "role": "proxy", "provenance": "a related species",
     "confidence": "estimated", "image": "photo.png",
     "camera": {"view": "side", "projection": "orthographic"}, "pose": "rest",
     "calibration": {"scale": 300, "origin": [320, 400]}}
  ]
}
```

| Field | Meaning |
| --- | --- |
| `role` | `design`: user drawn/approved; `generated`: generated view; `proxy`: anatomical stand-in (related animal/skeleton plate). Only approved design checks are required; others advisory. |
| `camera` | `view`: side/front/top in [inspection convention](reference-measure.md#orientation-and-mask); `flipX` mirrors. Non-orthographic projection unevaluated. |
| `pose` | Only `"rest"` against rest mesh; otherwise unevaluated (`reference.incompatiblePose`). |
| `crop` | [left, top, right, bottom] pixel rectangle evaluated. |
| `calibration` | `scale` px/recipe unit; `origin` projected world origin in pixels; optional `span` (recipe units) normalizes contour distances. Without it ≥2 anchors fit scale/origin. |
| `landmarks` | `at` pixel; `model`: `bone`, `region` (vertex centroid) or fixed `point`. `anchor` calibrates; other points measured. `visible: false` or ignored area excludes it. |
| `mask`, `ignore` | [Mask modes](reference-measure.md#orientation-and-mask); ignore rectangles/polygons for occluders, props, captions. |
| `regions` | Reference-sized label image; label color marks named engine regions. |
| `holdout` | Never fitted. |
| `checks` | `iou` (min); `contourP95` (max fraction of span); `landmark` (max fraction of span, with `landmark`); `regionIou` (min, with `region`). |
| `design` | Text-only intended `proportions` (build report `restProportions` keys), `assumptions`; JSON-pointer `limits` bound proposals. |

## Calibration and the lock

Lock freezes scale/position. Explicit calibration checked against anchors
(no anchors: `reference.unverifiedCalibration`); else ≥2 anchors fit.
Anchors outside crop or ignored are excluded. Miss >2% span (at least 2 px):
`reference.calibration`, unevaluated; verify view/flip/points. Re-lock after
image/manifest changes; `--against` requires same lock. GLB scoring converts
via recorded `metersPerUnit` (missing: `reference.units`, unavailable).

## What a comparison reports

`sheet.png`, per-view overlays, `comparison.json`, `findings.json`; recipe
also `rig_VIEW.png` bones. Grey agreement/red missing/blue extra; green
reference and magenta model points linked by line; flagged region outlined
in both colors; ignores hatched.

- View: `iou` (1 = complete overlap), contour distances, landmark errors,
  `coverage` fraction of reference foreground evaluated after crop/ignore.
- Region: e.g. `shorter along y by 0.0375, at the -y end`; unlabeled
  differences assigned nearest model region.
- `reference.gapClosed`/`gapOpened`: model fills/adds hole.
- `reference.contradiction`: sizes disagree >3% (with pixel tolerance).
- Shape differences within remeshing tolerance ignored (half known voxel,
  at least 1.5 px).
- Shape finding `owner` = limb/part/sculpt op; optional bounded `suggest`
  fields from brief `limits` are starting points, not diagnosis.

### Against an earlier comparison

`--against PREVIOUS/comparison.json`: better/worse/unchanged by view/region.
`reference.heldOutRegression`: held-out view worsened; if others improved,
the fit is specific to one angle.

## Proposals

```sh
globberator reference propose CANDIDATE.json --lock refs.lock.json --out work/proposal
```

Tries suggested fields or `--spec` variables via [optimizer](optimize.md),
inside brief `limits`, fits non-held-out views then compares all.
Writes `proposal.json`, does not edit recipe. Spec objective:
`{"metric": "reference", "name": "lock.json#SOURCE"}`; no held-out source.

## In checks and kept versions

```sh
globberator check RECIPE.json --references refs.lock.json
globberator keep RECIPE.json --references refs/manifest.json
```

`check` compares exact export; `keep` locks manifest on recipe (or accepts
lock), compares saved GLB. Later keeps reuse copied lock but don't compare
unless explicitly requested. Required failures/unevaluated checks fail the requested comparison and make
`checks.pass` false; valid files remain saved, failure disclosed.
Design `proportions` measured in builds, scored by check/keep, not
`reference compare --glb`. Compare earlier measured version with same lock
if available, not an unmeasured version automatically. Views that only worsen
(held-out or not) listed as `reference.worse`. Kept overlays/sheet/comparison
in `reference/`. See [keep](keep.md).

## Limits

Perspective photos, posed references, clips not scored. Changes inside an
outline need region labels, points or a gap.
