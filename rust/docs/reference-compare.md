# Compare a version with its references

Use `reference compare` to locate shape differences in outlines, gaps,
marked regions and landmarks across iterations. It scores calibrated
orthographic rest views: **side, front and top only**. Rear numerical
comparison isn't supported; use visual
`globberator render RECIPE --views rear --out views`, not a rear photo
labeled as front.
For timed 2D/3D landmarks, use [motion fit](motion-fit.md).

```sh
globberator reference render RECIPE.json --view side --scale 400 --out refs --id side
```

The render writes a silhouette and region labels and prints **one source
entry**, not a manifest. Save this UTF-8 JSON as `refs/manifest.json`,
replacing the entire quoted placeholder with the printed JSON object.
A rendered source isn't user-approved design evidence by default.

```json
{"format": "globberator.references", "version": 1, "sources": ["REPLACE_WITH_RENDER_OUTPUT"]}
```

```sh
globberator reference lock refs/manifest.json --recipe RECIPE.json --out refs.lock.json
globberator reference compare CANDIDATE.json --lock refs.lock.json --out work/cmp
globberator reference compare NEXT.json --lock refs.lock.json --out work/cmp2 --against work/cmp/comparison.json
```

## The manifest

For your own references, this is a complete example manifest (supply your
own PNGs and measurements). Image paths are relative to the manifest.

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
| `role` | `design` is drawn or approved by the user, `generated` a generated view, `proxy` an anatomical stand-in (related animal, skeleton plate). Only an `approved` design source makes checks required; other roles are advisory. |
| `camera` | `view` is `side`, `front` or `top`, in the [inspection convention](reference-measure.md#orientation-and-mask). `flipX` handles a mirrored image. A projection other than `orthographic` is unevaluated. |
| `pose` | Only `"rest"` is compared, against the rest mesh. Any other pose is unevaluated with `reference.incompatiblePose`. |
| `crop` | `[left, top, right, bottom]` in pixels. Only this rectangle is compared. |
| `calibration` | `scale` in pixels per recipe unit; `origin` is the pixel projection of world origin. Optional `span` (recipe units) normalizes contour distances. Without calibration, two or more anchors fit scale and origin. |
| `landmarks` | `at` is the pixel position. `model` is one of a `bone`, a `region` (the centroid of its vertices) or a fixed `point`. An `anchor` landmark calibrates the view. Other landmarks are measured. A landmark with `visible: false`, or one inside an ignored area, is not used. |
| `mask`, `ignore` | [Mask modes](reference-measure.md#orientation-and-mask). Ignore rectangles or polygons for occluders, props and captions. |
| `regions` | A label image the size of the reference. Each label's colour marks the pixels of the named engine regions. Changes inside the outline need labels to be located. |
| `holdout` | The view is never used to fit. If it gets worse while the others improve, the change fits one angle only. |
| `checks` | Declared design checks: `iou` (min), `contourP95` (max, as a fraction of the span), `landmark` (max, fraction of the span, with `landmark`), `regionIou` (min, with `region`). |
| `design` | For a text-only project, the intended `proportions` (the keys of `restProportions` in a build report) and the `assumptions` behind them. `limits` bound any proposal by JSON pointer. |

## Calibration and the lock

`reference lock` freezes scale and position for all candidate comparisons.
Explicit calibration is checked against anchors (without anchors:
`reference.unverifiedCalibration`). Without calibration, two or more anchors
set scale and position. Anchors in ignored areas or outside crop aren't used.
Anchor miss beyond 2% of span (at least 2 px) gives
`reference.calibration` and an unevaluated view: check view, flip or points.
Re-lock after image/manifest changes; comparisons with different locks
can't be set against each other.

Exported GLBs return to recipe units via recorded `metersPerUnit`; without
it, scoring is unavailable (`reference.units`).

## What a comparison reports

It writes `sheet.png`, an overlay for each view, `comparison.json` and `findings.json`, and
for a recipe `rig_VIEW.png` with the bones.

In an overlay, grey is where both agree, red is missing from the model, and blue is
extra. Reference points are green and the model's magenta, joined by a line. A region with
a finding is outlined in the same two colors, so an eye that moved shows inside a perfect
outline. Ignored areas are hatched.

- **For each view:** `iou` (1 = complete overlap), contour distances and
  landmark errors; `coverage` is the fraction of reference foreground evaluated after
  crop/ignore.
- **For each region:** what changed, such as `shorter along y by 0.0375, at the -y end`.
  Without labels in the reference, a difference goes to the nearest region of the model.
- **`reference.gapClosed` and `gapOpened`:** a hole that the model fills, or adds.
- **`reference.contradiction`:** two views disagree on size (over 3%,
  with pixel tolerance). Check the references.
- Shape findings ignore differences within remeshing tolerance
  (half a voxel when known, at least 1.5 pixels).

A finding about shape has `owner`, the limb, part or sculpt op it belongs to, and may have
`suggest`, fields to try with bounds from the brief's `limits`. They are places to start, not
a diagnosis.

### Against an earlier comparison

`--against PREVIOUS/comparison.json` lists what became better, worse or stayed, for each view
and region. `reference.heldOutRegression` means that a held-out view got worse. When the other
views improved at the same time, the change fits one angle only.

## Proposals

```sh
globberator reference propose CANDIDATE.json --lock refs.lock.json --out work/proposal
```

This tries the suggested fields, or variables of `--spec`, with the
[optimizer](optimize.md). It fits the views that are not held out, stays inside the brief's
`limits`, and then compares every view. It writes `proposal.json` and leaves your recipe
alone. A spec can name its own objectives as `{"metric": "reference", "name":
"lock.json#SOURCE"}`. A held-out view can't be one.

## In checks and kept versions

Optional exact-export comparisons:

```sh
globberator check RECIPE.json --references refs.lock.json
globberator keep RECIPE.json --references refs/manifest.json
```

- `check` compares the exported file. `keep` locks the manifest on that
  recipe and compares its exported GLB; subsequent kept versions reuse
  the same copied lock without comparison unless explicitly requested. You can give a lock instead.
- `checks.pass` is false when a required check fails or is unevaluated.
  Design `proportions` are measured during builds: `reference compare --glb`
  can't score them, but `check` and `keep` do.
- A version is compared with earlier measured evidence for the same lock, if available. An earlier unmeasured version is not compared automatically.
- A requested comparison fails when a required check fails or can't be evaluated. The failure is disclosed without blocking valid saved files. A view that only
  became worse, held out or not, is listed under `reference.worse`. See [keep](keep.md).
- The overlays, the sheet and `comparison.json` are in the version's `reference/`.

## Limits

- Perspective photos, posed references and clips aren't scored.
- A change inside the outline is found only with region labels, points or a gap.
