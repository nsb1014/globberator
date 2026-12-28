# Compare a version with its references

`reference compare` shows where a creature differs from its reference views, and which
fields of the recipe are likely to fix it. It looks at the outline, the gaps in it, marked
regions and named points.

A view is scored only when it is orthographic, shows the rest pose, and its anchor points
fit the model. Anything else is **unevaluated**, with the reason.

```sh
globberator reference render RECIPE.json --view side --scale 400 --out refs --id side
```

Save the following as UTF-8 JSON in `refs/manifest.json`, replacing the quoted
placeholder with the entire JSON object printed by the render command.

```json
{"format": "globberator.references", "version": 1, "sources": ["REPLACE_WITH_RENDER_OUTPUT"]}
```

```sh
globberator reference lock refs/manifest.json --recipe RECIPE.json --out refs.lock.json
globberator reference compare CANDIDATE.json --lock refs.lock.json --out work/cmp
globberator reference compare NEXT.json --lock refs.lock.json --out work/cmp2 --against work/cmp/comparison.json
globberator reference propose CANDIDATE.json --lock refs.lock.json --out work/proposal
globberator check RECIPE.json --references refs.lock.json
globberator keep RECIPE.json --references refs/manifest.json
```

## The manifest

A manifest lists the references. Paths in it are relative to it.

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
    {"id": "front", "role": "design", "approved": true, "holdout": true, "...": "..."},
    {"id": "photo", "role": "proxy", "provenance": "a related species", "confidence": "estimated", "...": "..."}
  ]
}
```

| Field | Meaning |
| --- | --- |
| `role` | `design` is drawn or approved by the user. `generated` is a generated view. `proxy` is an anatomical stand-in, such as a related animal or a skeleton plate. Only an `approved` design source can make a check required. Findings from other roles are `advisory` and are listed for artistic review. |
| `camera` | `view` is `side`, `front` or `top`, in the [inspection convention](reference-measure.md#orientation-and-mask). `flipX` handles a mirrored image. A projection other than `orthographic` is unevaluated. |
| `pose` | Only `"rest"` is compared, against the rest mesh. Any other pose is unevaluated with `reference.incompatiblePose`. |
| `crop` | `[left, top, right, bottom]` in pixels. Only this rectangle is compared. |
| `calibration` | `scale` in pixels per unit, and the pixel `origin` that the world origin projects to. `span`, in units, is optional and is what contour distances are divided by. Without a calibration, two or more anchors fit the scale and origin. |
| `landmarks` | `at` is the pixel position. `model` is one of a `bone`, a `region` (the centroid of its vertices) or a fixed `point`. An `anchor` landmark calibrates the view. Other landmarks are measured. A landmark with `visible: false`, or one inside an ignored area, is not used. |
| `ignore` | Rectangles or polygons that the comparison skips, such as occluders, props and captions. |
| `regions` | A label image the size of the reference. Each label's colour marks the pixels of the named engine regions. Changes inside the outline need labels to be located. |
| `holdout` | The view is never used to fit. If it gets worse while the others improve, the change fits one angle only. |
| `checks` | Declared design checks: `iou` (min), `contourP95` (max, as a fraction of the span), `landmark` (max, fraction of the span, with `landmark`), `regionIou` (min, with `region`). |
| `design` | For a text-only project, the intended `proportions` (the keys of `restProportions` in a build report) and the `assumptions` behind them. `limits` bound any proposal by JSON pointer. |

`reference render` draws a view of a recipe and its region labels, and prints the source
to put in the manifest, not the entire manifest. Wrap that entry in a manifest in the same directory as its images.
The rendered source is not user-approved design evidence by default.

## Calibration and the lock

`reference lock` works out the scale and position of each view once, on one recipe. Every
comparison uses them unchanged, so the pictures never shift to fit a new version.

- With a `calibration`, the anchors check it. Without anchors it is used, and reported as
  `reference.unverifiedCalibration`. Without a `calibration`, two or more anchors set the
  scale and position.
- `reference.calibration` means the anchors miss by more than 2% of the span. Look for a
  wrong view, a wrong flip or a misplaced point. The view is unevaluated.
- An anchor in an `ignore` area or outside the `crop` isn't used.
- If a reference image or the manifest changes, lock again. Comparisons made with another
  lock can't be set against each other.

An exported file is brought back to recipe units with the `metersPerUnit` it records. A
file without it can't be scored (`reference.units`).

## What a comparison reports

It writes `sheet.png`, an overlay for each view, `comparison.json` and `findings.json`, and
for a recipe `rig_VIEW.png` with the bones.

In an overlay, grey is where both agree, red is missing from the model, and blue is
extra. Reference points are green and the model's magenta, joined by a line. A region with
a finding is outlined in the same two colors, so an eye that moved shows inside a perfect
outline. Ignored areas are hatched.

- **For each view:** `iou`, how much of the two outlines overlaps (1 is all of it), the
  distance between them, and how far each point is off.
- **For each region:** what changed, such as `shorter along y by 0.0375, at the -y end`.
  Without labels in the reference, a difference goes to the nearest region of the model.
- **`reference.gapClosed` and `gapOpened`:** a hole that the model fills, or adds.
- **`reference.contradiction`:** two views give the same thing different sizes, by over 3%.
  Fix the references first.
- **Differences under half a voxel don't count,** because meshing the same clay again can move
  an edge that far.

A finding about shape has `owner`, the limb, part or sculpt op it belongs to, and may have
`suggest`, fields to try with bounds from the brief's `limits`. They are places to start, not
a diagnosis.

`checks.pass` is false when a required check fails or can't be evaluated. Only an approved
design source can require one. Design `proportions` are measured while building, so
`reference compare --glb` can't score them, but `check` and `keep` do.

### Against an earlier comparison

`--against PREVIOUS/comparison.json` lists what became better, worse or stayed, for each view
and region. `reference.heldOutRegression` means that a held-out view got worse. When the other
views improved at the same time, the change fits one angle only.

## Proposals

`reference propose` tries the suggested fields, or the variables of `--spec`, with the
[optimizer](optimize.md). It fits the views that are not held out, stays inside the brief's
`limits`, and then compares every view. It writes `proposal.json` and leaves your recipe
alone. A spec can name its own objectives as `{"metric": "reference", "name":
"lock.json#SOURCE"}`. A held-out view can't be one.

## In checks and kept versions

- `check RECIPE --references LOCK.json` compares the exported file, and fails when a
  required check does.
- `keep RECIPE.json --references MANIFEST.json` locks the manifest on that recipe
  and compares the exported GLB with it. Every version kept after it is compared
  with the same lock, which is copied into its folder. You can give a lock instead.
- A version is also compared with the last good one. If that one has no comparison
  with this lock, it is compared first, in `reference_before/`.
- A version fails when a required check fails or can't be evaluated. A view that only
  became worse, held out or not, is listed under `reference.worse`. See [keep](keep.md).
- The overlays, the sheet and `comparison.json` are in the version's `reference/`.

## Limits

- Perspective photos, posed references and clips aren't scored.
- A change inside the outline is found only with region labels, points or a gap.
