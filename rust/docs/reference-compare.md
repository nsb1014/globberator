# Compare a candidate with its references

`reference compare` shows where a candidate differs from its reference views
and which recipe controls are likely to fix it. It compares full silhouettes,
not only the outer profile. It also compares region masks, named landmarks and
the gaps inside a silhouette. Each finding names the region, the direction of
the difference and the owning instance, bones and sculpt ops. It also gives an
overlay image and a command to reproduce it.

The comparison is quantitative only where the view is known. A view needs an
orthographic camera, a rest pose and a calibration that its anchor landmarks
agree with. A missing image or a view that fails any of these is reported as
**unevaluated**, with the reason, and never gets a score.

```sh
globberator reference render RECIPE.json --view side --scale 400 --out refs --id side
globberator reference lock refs/manifest.json --recipe RECIPE.json --out refs.lock.json
globberator reference compare CANDIDATE.json --lock refs.lock.json --out work/cmp
globberator reference compare NEXT.json --lock refs.lock.json --out work/cmp2 --against work/cmp/comparison.json
globberator reference propose CANDIDATE.json --lock refs.lock.json --out work/proposal
globberator check RECIPE.json --references refs.lock.json
globberator run init RUN --recipe RECIPE.json --references refs/manifest.json
```

## The manifest

A manifest lists every reference source with its role, camera, pose and
calibration. It also records the source's landmarks, masks, ignored areas and
provenance. Paths are relative to the manifest.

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
| `holdout` | The view is never used to fit and only checks. A regression in it is an error. |
| `checks` | Declared design checks: `iou` (min), `contourP95` (max, as a fraction of the span), `landmark` (max, fraction of the span, with `landmark`), `regionIou` (min, with `region`). |
| `design` | For a text-only project, the intended `proportions` (the keys of `proportions` in a candidate report) and the `assumptions` behind them. `limits` bound any proposal by JSON pointer. |

`reference render` writes a known orthographic silhouette and its region
label image. It also prints the manifest source for them, which you can use as
a starting point or as a stand-in until a drawing exists. The silhouette is
opaque on a transparent background, and each region has its own label colour.

## Calibration and the lock

`reference lock` resolves every source once, against a fixed subject
(normally the run's starting recipe). It records the transform for each view
(scale, origin, axes and flip), the anchor residuals and the span.

- With an explicit `calibration`, the anchors verify it. Without anchors the
  calibration is used but reported as `reference.unverifiedCalibration`.
- Without one, at least two anchors fit a single scale and offset by least
  squares.
- An anchor inside an `ignore` area or outside the `crop` is not used, the
  same rule the comparison applies to every pixel. The lock lists it under
  `ignoredAnchors` with a `reference.anchorIgnored` note.
- An anchor residual over 2% of the span, and at least 2 px, gives
  `reference.calibration` and leaves the view unevaluated. This is what a
  wrong view, a wrong flip or a misplaced landmark produces. For example, a
  front image declared as a side view has both eyes on one point in the side
  projection, and its anchors miss by tens of pixels.

Every comparison reuses the lock unchanged, so scale and alignment never move
between candidates. The lock also stores a digest of the manifest and every
image it names. A comparison refuses references that have changed since the
lock. Reference measurements stay fixed for a run; to change them, start a new
run.

A lock works in **recipe units**: its transforms map recipe units to pixels,
and `units.space` says so.

- A recipe build is compared as it is laid out.
- An exported GLB is in metres, scaled by the `metersPerUnit` recorded in
  its scene extras. Its mesh and joints are divided by that value together
  before projection, so a recipe exported at 2 m per unit still matches its
  references. The comparison's `units` records the conversion.
- A GLB that records no `metersPerUnit` is in unknown units. Every view is
  `unevaluated` with a `reference.units` error, so its required checks do
  not pass. Nothing can be locked on it.

The lock's `lockId` identifies its calibration. It is a digest of the
manifest digest and, for each source, the status, transform, span, tolerance
and holdout. Locking the same images on two meshes with different anchor
spacing gives two different fits and two ids. Every comparison records the
`lockId` it used. `--against` refuses an earlier comparison made with another
calibration, and `compare` refuses a lock whose calibration was edited after
it was written.

## What a comparison reports

`reference compare` writes `comparison.json`, `findings.json`, an overlay
image per view and `sheet.png`. When the subject is a recipe build, it also
writes `rig_VIEW.png`. All of these are static files that need no browser.

- **Masks:** both silhouettes, rasterised on the reference's own pixel grid
  through the locked transform. The model is depth-tested, so each pixel
  knows which region is in front. The overlay shows agreement in grey, missing
  pixels (in the reference only) in red and extra pixels (on the model only)
  in blue. Ignored areas are hatched. Reference landmarks are green, their
  model counterparts magenta, and a line joins each pair. Each region with a
  finding is outlined the same way: green where the reference has it, magenta
  where the model has it. A change inside the outline, such as a moved eye
  or a filled gap, is therefore visible even when the silhouette agrees.
- **Metrics:**
  - Intersection over union of the silhouettes.
  - The median and 95th percentile symmetric contour distance, in pixels and
    divided by the span.
  - Each landmark's error in pixels and as a fraction of the span, with its
    world offset.
  - The number of usable landmarks.
  - Mask coverage: the share of the reference silhouette that is not ignored.
  - An empty outline or a missing landmark is `unavailable`, never zero.
  - Ignored pixels count in no measure. An outline pixel is one beside
    usable background, so the edge of an ignore area or the crop is not an
    outline. Ignored outline pixels are neither measured from nor measured
    to, so nothing drawn inside an ignored area changes the contour.
- **Regions:** per label, the IoU, the missing and extra pixels, and a
  description such as `shorter along y by 0.0375, at the -y end`,
  `shifted +y by 0.0519` or `broader along x by 0.0675`.
  - A boundary moves by up to half a voxel when the clay is remeshed, so
    pixels within half a voxel (at least 1.5 px) of the other mask are not
    counted as a difference (`beyondBand`).
  - Without labels, every discrepant pixel is assigned to the model region
    that owns it or is nearest to it (`attributed`).
- **Gaps:** a hole in the reference that the model fills is
  `reference.gapClosed`. A hole on the model that the reference fills is
  `reference.gapOpened`.
- **Legacy profile:** the old 32-strip outer profile, kept for compatibility.
  An eye moved on the flank, an arm shortened in front of the body or a gap
  filled under an arch leave that profile unchanged. The masks, regions and
  gaps above still find each of them.
- **Contradictions:** two views that see the same world axis must agree on the
  extent of the reference along it (within 3%, and 3 px). A disagreement is
  `reference.contradiction`.
- **Design:** the `proportions` and `assumptions` from the manifest. A
  proportion is measured on a recipe build and is unevaluated for a GLB.

Each finding carries `code`, `severity` (`error`, `warning`, `advisory` or
`info`), `source`, `view`, `role`, `holdout`, `region`, `owner` (the
instances, bones and sculpt ops), `detail`, `measure`, `evidence` (the overlay
path), `lod`, `frame` (rest) and `reproduce`. A shape finding also carries
`suggest`: numeric controls on the owning instance to try, with bounds taken
from the brief's `limits` or a quarter either way.

`checks` lists every declared check as passed, failed or unevaluated, and
`checks.pass` is false if any required check fails or cannot be evaluated.
Only an approved design source can require a check, whether or not the view
could be scored. A missing generated or proxy image is unevaluated and
advisory, so it never blocks.

Design `proportions` are measured on a recipe build. The build measures
them on the delivered asset before export scaling, with the build's own
voxel, smoothing and sculpt options, and stores them as `restProportions`
in its report. `check --references` and `run finish` use those values, and
`design.measuredOn` says where they came from. A required text-only
proportion therefore passes or fails delivery the same way it does at
candidate time.

### Against an earlier comparison

`--against PREVIOUS/comparison.json` compares two candidates against the same
lock (the same `lockId`). For each view it lists gains, regressions and unchanged measures
(IoU, contour p95 and landmark error), and the same for each region.
Regions are compared by their pixels beyond the band. A held-out view that
regresses gives `reference.heldOutRegression`. When the fitted views improved
at the same time, the finding says that the change fits one angle only.

## Proposals

`reference propose` takes the controls suggested by the fitted views'
findings, or the variables of `--spec`, and searches them with the
[optimizer](optimize.md) against the fitted views only. A fitted view is a
calibrated view of the current lock that is not held out. Each objective is
`{"metric": "reference", "name": "lock.json#SOURCE"}`, which is one minus
that view's IoU, where `lock.json` is the copy of the current lock that
`propose` writes into its output folder.

- A `--spec` objective that names another lock or a held-out or
  uncalibrated view is refused.
- A spec without reference objectives gets every fitted view.
- The result lists `objectiveViews`, the views actually scored.
- `optimize` refuses a held-out reference objective as well. The search stays inside the brief's `limits`. It then
compares the result with the start on every view, held-out views included,
and lists each view's gains, regressions and unchanged measures. The
proposal is written as `proposal.json`, and the source recipe is not touched.

## In checks and runs

- `check RECIPE --references LOCK.json` compares the **exported GLB**'s top
  LOD and adds a blocking `reference` gate. A clean GLB with the wrong
  silhouette passes the structural gates and still fails a declared design
  check.
- `run init RUN --references MANIFEST.json` locks the manifest on the start
  recipe as `RUN/reference.lock.json`.
- `run candidate` then does the following:
  - It compares the candidate with the lock, and with the last accepted
    candidate.
  - It writes `candidates/N/reference/` and `candidates/N/findings.json`.
    The findings file holds every finding: reference, sculpt, seams and
    anatomy.
  - It records `review`, listing the checks that passed, failed or were
    skipped (with the reason) and those that need artistic review.
  - For each clip in `--clips`, it plots contact heights.
- Each candidate records the `lockId` and the accepted `baseline` its
  comparison used. `run accept` uses evidence for the current lock and the
  current accepted candidate. If the stored evidence is for another lock,
  no lock, or an older baseline, it compares the candidate again first and
  keeps the new comparison with the candidate, marked `recomputed`. This
  covers a candidate made before the references were locked, and one queued
  behind a candidate that was accepted since.
- An accepted candidate from before the lock is compared with the lock
  beside its own report (`reference_baseline/`), so later candidates still
  have a baseline.
- `run accept` refuses a candidate when its required reference checks fail
  or are unevaluated. `--allow-regression` never overrides that. It also
  refuses a held-out regression unless you pass `--allow-regression` with a
  `--note` saying why, and that acceptance is recorded.
- `run finish` compares the delivered GLB and reports the reference gate.

There is no offline viewer yet. The overlays, sheets, plots and JSON are
the review output.

## Limits

- Only orthographic rest-pose views are scored. Perspective photos, posed
  references and clips are unevaluated.
- Differences under half a voxel are treated as remeshing.
- A change inside the outline is located only with region labels, landmarks
  or a gap. Global masks cannot see it.
- Suggestions point at numeric fields of the owning instance. They are
  starting points for a bounded search, not a diagnosis of intent.
