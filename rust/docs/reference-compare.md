# Compare a version with its references

Orthographic rest side/front/top only; rear visual [convention](reference-measure.md#orientation-and-mask),
timed [motion fit](motion-fit.md).

```sh
globberator reference lock refs/manifest.json --recipe RECIPE --out refs.lock.json
globberator reference compare CANDIDATE.json --lock refs.lock.json --out work/cmp
```
`reference render` (see `globberator help reference render`) outputs silhouette/labels + one source JSON
entry (not manifest, not approved). UTF-8 manifest sources array.

## The manifest

```json
{"format":"globberator.references","version":1,"sources":[{"id":"side","role":"design","approved":true,"provenance":"user sketch","confidence":"measured","image":"side.png","camera":{"view":"side"},"calibration":{"scale":400,"origin":[320,400]},"checks":[{"name":"outline","metric":"iou","min":0.94}]}]}
```

Paths relative to manifest. Optional brief, design:
`{"proportions":{"body_depth":{"target":0.3,"tolerance":0.05,"required":true}},"assumptions":["tail length"],"limits":{"/spine/0/w":[0.12,0.2]}}`.
Text-only proportions = build restProportions keys; limits JSON pointers bound proposals.

Source fields:
- role design=user drawn/approved, generated=generated view, proxy=anatomical stand-in.
  approved defaults false; only approved design may require checks; others advisory. confidence measured/estimated/design.
- camera view side/front/top, projection orthographic default (else unevaluated), flipX;
  pose rest default (else reference.incompatiblePose); crop L,T,R,B px evaluated only.
- calibration scale px/recipe unit, origin projected world-zero pixel, optional
  span recipe units (contour normalization).
- landmarks map: `{"eye":{"at":[118,118],"model":{"region":"eye_L"}}}`.
  at px, model one bone/region(vertex centroid)/fixed point XYZ; anchor true fits;
  other measured; visible false/ignored excluded.
- [mask](reference-measure.md#orientation-and-mask); ignore entries rect[L,T,R,B] or polygon[[x,y],...], optional note; skip occluders/props/captions.
- regions `{"image":"regions.png","labels":{"eye":{"color":[90,81,160],"regions":["eye_L"]}}}`
  same-size label image, RGB→engine regions. holdout true never fitted.
- checks (required default true): iou/regionIou min (latter region); contourP95/landmark max fraction
  of span (latter landmark).

## Calibration and the lock

Freeze scale/origin; explicit calibration checked vs anchors (none:
reference.unverifiedCalibration), else ≥2 anchors. Crop/ignore excludes
anchors; miss >2% span (min2px)→reference.calibration unevaluated; check
view/flip/points. Re-lock changed image/manifest; against same lock only.
GLB metersPerUnit→recipe units; missing reference.units no score.

## What a comparison reports

sheet.png/overlays/comparison.json/findings.json; recipe rig_VIEW.png bones.
Grey shared/red missing/blue extra; green ref/magenta model points linked,
flagged region both outlines, ignore hatched. iou1=complete overlap; contour/landmark
error, coverage evaluated fraction of reference foreground after crop/ignore. Unlabeled changes nearest
model region; region delta e.g. shorter along y by .0375 at -y end.
reference.gapClosed/reference.gapOpened=filled/added hole; reference.contradiction
>3% size disagreement (px tolerance). Shape tolerance half known voxel (min1.5px).
owner limb/part/sculpt op, suggest bounded by limits, not diagnosis.

### Against an earlier comparison

--against PREVIOUS/comparison.json better/worse/same by view/region;
reference.heldOutRegression heldout worse, other improve=one-angle fit.

## Proposals

`globberator help reference propose`; suggested fields/--spec variables within limits;
fit nonheldout, compare all; writes proposal.json, recipe unchanged.
[Reference objective](optimize.md) excludes held-out.

## In checks and kept versions

check RECIPE --references LOCK exact export; keep RECIPE --references MANIFEST|LOCK locks
on recipe, compares GLB; later compare on request ([keep](keep.md#references-and-standards)).
Required fail/unevaluated: comparison fails, checks.pass false; disclosed, valid files saved. Proportions
build/check/keep, not reference compare --glb. Prior measured same lock only;
only worsening views (heldout or not)→reference.worse; kept overlays/sheet/comparison in reference/.

## Limits

No perspective/posed/clip scores; interior changes need labels/points/gaps.
