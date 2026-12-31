# Compare a version with its references

Only orthographic rest views (side, front and top) are scored. Review rear
views visually using the [inspection convention](reference-measure.md#orientation-and-mask).
For timed landmarks, see [motion fit](motion-fit.md).

```sh
globberator reference lock refs/manifest.json --recipe RECIPE --out refs.lock.json
globberator reference compare CANDIDATE.json --lock refs.lock.json --out work/cmp
```

`reference render` (see `globberator help reference render`) outputs a
silhouette, region labels and one source JSON entry, not a manifest.
Put the entry in the UTF-8 manifest's `sources` array. It is not approved
by default.

## The manifest

```json
{"format":"globberator.references","version":1,"sources":[{"id":"side","role":"design","approved":true,"provenance":"user sketch","confidence":"measured","image":"side.png","camera":{"view":"side"},"calibration":{"scale":400,"origin":[320,400]},"checks":[{"name":"outline","metric":"iou","min":0.94}]}]}
```

Paths are relative to the manifest. The `brief` and `design` fields are optional.
Example `design` object:
`{"proportions":{"body_depth":{"target":0.3,"tolerance":0.05,"required":true}},"assumptions":["tail length"],"limits":{"/spine/0/w":[0.12,0.2]}}`.
Text-only proportions use the build's `restProportions` keys.
`limits` are JSON pointers that bound proposals.

Source fields:

- Use `role: "design"` for a source drawn or approved by the user. A
  `generated` source is a generated view; a `proxy` is an anatomical stand-in.
  `approved` defaults to false. Only approved design sources may require
  checks; others are advisory. `confidence` is `measured`, `estimated` or `design`.
- `camera.view` is side, front or top. `projection` defaults to orthographic;
  other projections are unevaluated. `flipX` mirrors the view.
  `pose` defaults to rest (otherwise `reference.incompatiblePose`).
  Only the `crop` rectangle [left, top, right, bottom] in pixels is evaluated.
- `calibration.scale` is pixels per recipe unit. `origin` is the pixel
  projection of world origin. Optional `span` in recipe units normalizes
  contour distances.
- `landmarks` map: `{"eye":{"at":[118,118],"model":{"region":"eye_L"}}}`.
  `at` is in pixels. `model` names one bone, region (vertex centroid) or
  fixed XYZ point. An `anchor: true` landmark calibrates the view; others are
  measured. `visible: false` or ignored landmarks are excluded.
- See [mask](reference-measure.md#orientation-and-mask).
  `ignore` entries use a pixel `rect` [left, top, right, bottom] or a
  `polygon` of [x,y] points, with optional `note`. They exclude occluders,
  props and captions.
- `regions`: `{"image":"regions.png","labels":{"eye":{"color":[90,81,160],"regions":["eye_L"]}}}`.
  The label image is the same size as the reference. RGB colors identify
  engine regions. A `holdout: true` view is never fitted.
- A check's `required` defaults to true. `iou` and `regionIou` take `min`
  (`regionIou` also names the `region`). `contourP95` and `landmark` take
  `max` as a fraction of span (`landmark` also names the landmark).

## Calibration and the lock

The lock fixes scale and origin. Explicit calibration is checked against
anchors (without anchors: `reference.unverifiedCalibration`). Otherwise,
at least two anchors fit the calibration. Anchors outside the crop or in
ignored areas are excluded. An anchor miss over 2% of span (minimum
threshold 2 pixels) gives `reference.calibration` and leaves the view
unevaluated. Check view, flip and points.
Re-lock changed images or manifests. `--against` requires the same lock.
A GLB's recorded `metersPerUnit` converts to recipe units. Without it,
`reference.units` means the score is unavailable.

## What a comparison reports

Outputs: `sheet.png`, overlays, `comparison.json`, `findings.json`, and
`rig_VIEW.png` with bones for a recipe. Grey means shared, red missing
and blue extra. Green reference points and magenta model points are linked.
Flagged regions have both outlines; ignored areas are hatched.
`iou` of 1 means complete overlap. Contour and landmark errors are measured.
`coverage` is the fraction of reference foreground evaluated after crop
and ignore. Unlabeled differences go to the nearest model region. A region
difference may be reported as shorter along Y by .0375 at the −Y end.

- `reference.gapClosed` or `reference.gapOpened`: the model fills or adds a hole.
- `reference.contradiction`: size disagreement over 3%, with pixel tolerance.
- Shape tolerance is half the known voxel size, at least 1.5 pixels.
- `owner` identifies the limb, part or sculpt operation. `suggest` fields
  are bounded by limits; they are not a diagnosis.

### Against an earlier comparison

`--against PREVIOUS/comparison.json` lists better, worse or unchanged
results by view and region. `reference.heldOutRegression` means a held-out
view worsened. If other views improved, the fit favors one angle.

## Proposals

See `globberator help reference propose`. Proposals try suggested fields
or `--spec` variables within limits. They fit non-held-out views, then
compare all views. They write `proposal.json` without changing the recipe.
A [reference objective](optimize.md) excludes held-out views.

## In checks and kept versions

`check RECIPE --references LOCK` compares the exact export.
`keep RECIPE --references MANIFEST|LOCK` locks the manifest on the recipe
and compares the GLB. Later comparisons run on request
([keep](keep.md#references-and-standards)).
A required failed or unevaluated check fails the comparison and sets
`checks.pass` false. The failure is disclosed, and valid files remain saved.
Proportions are measured by build, check and keep, not `reference compare --glb`.
Only a previously measured version with the same lock is compared.
`reference.worse` lists views that only worsened, including held-out views.
Kept overlays, sheet and comparison are in `reference/`.

## Limits

Perspective images, posed references and clips are not scored. Changes
inside the outline need region labels, points or gaps.
