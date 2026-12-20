# Phase 6 acceptance: reference comparison and visual review

Evidence for [phase 6 of the construction roadmap](../construction-roadmap.md#phase-6).
Every check runs from a repository checkout with Cargo. No CI, packaging or
browser is involved. The workflow is described in
[compare a candidate with its references](../../rust/docs/reference-compare.md).

```sh
cargo test --manifest-path rust/Cargo.toml --locked --release --workspace
cargo build --manifest-path rust/Cargo.toml --locked --release -p gb-cli
rust/tools/phase6_evidence.sh rust/target/release/globberator work/phase6-evidence
```

The script runs the phase 6 tests with their scratch directories inside
`WORK_DIR`, so every reference, lock, comparison, overlay and GLB the tests
assert on stays there. It then reads those files with the Python standard
library and prints the values below. Finally it runs the command line on
the fixture once more, from `reference render` to `reference compare`.
Nothing it writes is committed.

## The fixture and its references

The fixture is a version 2 `blank` trunk at voxel 0.016 with three features
chosen so that each edit is invisible to the outer profile in at least one view:

- a mirrored eye (`prims` part at station `r1`, theta 15, depth 1.1, radius 0.04);
- an arch of three cones that leaves an internal gap in the side view;
- a mirrored two-segment arm (`[0.05, 0, 0]`, then `[0, -0.09, 0]`).

`reference render` draws its exact orthographic projections at 400 px per
metre for side, front and top. Each image comes with region labels and
landmarks, using the renderer's camera convention (`silhouette::projection`).
In the manifest, side and front are approved design sources, top is
`generated`, and front is held out. Each source declares
`{"metric": "iou", "min": 0.94}`. `reference lock` resolves the calibration once
against the starting recipe. It also records the sha256 of the manifest and
every image, so later candidates are scored on the same pixels with the same
transform.

Against its own projections the fixture scores IoU 1.0 in all three views,
with an anchor residual of 0 px and no findings.

## Four edits the outer profile does not see

Each edit is applied separately. The table shows the legacy 32-strip profile
change in the side view, which is the view that shows the eye, the arm and
the gap. It also shows what the comparison reports there, or in the front
view for the trunk:

| Edit | Legacy profile change | Finding | Owner | First suggested controls |
| --- | --- | --- | --- | --- |
| eye theta 15 → 35 | side 0.0000 | `reference.region` eye_L: shifted +y by 0.0519 (narrower along y by 0.0075) | `/parts/0` | mount bind, theta, depth, shape centre |
| arm segment `[0,-0.09,0]` → `[0,-0.05,0]` | side 0.0000 | `reference.region` arm_L: shorter along y by 0.0375, at the −y end | `/limbs/0` | `segments/0/*`, `segments/1/*` |
| filler fills the arch | side 0.0000 | `reference.gapClosed`: a 3479 px gap is 98% filled, near arch | `/parts/1` | mount bind, theta, depth, shape size |
| trunk w → 0.19 | side 0.0008, front 0.2041 | `reference.region` body in front: broader along x by 0.0675 | `/spine` | `spine/0/w`, `spine/0/h`, `spine/1/w`, `spine/1/h` |

The eye and the arm also move landmarks: the eye is 21.6 px (5.4% of the
span) from its reference in the side view. In the front view, its IoU of
0.9181 fails the declared check. The trunk fails front and top
(IoU 0.8101 and 0.7957). The side view stays at 0.9988, and its outline
moves by 0.0008 because the height is unchanged. Every finding has a
severity, an evidence overlay, the LOD and frame it was measured on, its
owner (instances, dominant bones and sculpt ops) and a `reproduce` command.

The region band is max(1.5 px, half a voxel at the reference scale). At
400 px/m a voxel is 6.4 px, so remeshing noise along a region's edge does
not count as a change. The band and the `beyondBand` pixel count are in
each region row.

## A marked occlusion

A post (40 × 220 px) drawn across the rump of the side reference:

- marked in `ignore`: IoU 1.0, coverage 0.89, no shape finding;
- unmarked: IoU 0.951 and `body: 3317 px missing, 0 px extra; shorter along y
  by 0.1550, at the +y end`.

## A wrong camera and missing inputs

The front image declared as a side view gives an anchor residual of 67.5 px,
against 2.75 px allowed (2% of its 138 px span). The lock records the view as
`unevaluated` with a `reference.calibration` error finding. Its required
check is unevaluated rather than scored, so `checks.pass` is false. A missing
image gives `image not_drawn_yet.png is missing` and stays unevaluated. A
text-only manifest reports `no image: image comparisons are not evaluated`
and checks its stored design proportions and assumptions instead.

## A regression in the held-out view

The front check is loosened to 0.8 for this test. Two iterations are compared
against the same lock: the short-arm candidate, then a revision that lengthens
the arm and swings it out (`segments/0 = [0.14, 0, 0]`). Against the first:

- side (fitted) **improved**: arm_L IoU 0.790 → 0.875, off-band pixels 197 → 22;
- front (held out) **regressed**: IoU 0.958 → 0.868, contour p95
  0.065 → 0.131, landmark error 0 → 0.005.

The result is `reference.heldOutRegression`. `run accept` refuses the second
candidate and names the held-out view. `run accept --allow-regression` accepts
it and records the trade in the run.

## A valid GLB with the wrong silhouette

`check --references` compares the exported GLB's LOD0, which is the file
being delivered. The fixture passes every gate. The broadened trunk passes
all 5 structural gates and fails the blocking `reference` gate:
`front silhouette` 0.810 is below 0.94 and is required. `top silhouette` is
0.796 and is reported, but it does not block, because top is generated.

## A proposal

`reference propose` on the short arm searches the suggested controls with the
optimizer's `reference` metric, using 1 − IoU on the fitted views only, inside
the manifest's limits. After 24 evaluations it changes
`/limbs/0/segments/1/1` from −0.05 to −0.0625. The result is then compared in
every view:

- side improved (arm_L 0.790 → 0.848);
- front improved;
- top unchanged.

The original reference measurements are never refitted.

## Views that disagree

A second front source drawn from a broader trunk disagrees on the x extent
with both front and top (0.4200 against 0.4950). Each disagreement is a
`reference.contradiction` finding. The threshold is max(3% of the extent,
3 px).

## Review output

Each comparison writes:

- `comparison.json`;
- `findings.json`;
- an overlay for each view (`overlay_*.png`) with:
  - missing silhouette in red and excess in blue;
  - ignored areas hatched;
  - the reference outline (green) and model outline (magenta) of every
    changed region, so the eye shift and the filled gap are visible even
    though the outer silhouette is unchanged;
  - landmark errors drawn from the reference to the model;
- skeleton and weight overlays (`rig_*.png`), coloured by each pixel's
  dominant bone, with the bones drawn over the top;
- a `sheet.png` that tiles them with their labels.

`run candidate` adds:

- the comparison against the run's lock and against the last accepted
  candidate;
- contact plots for the requested clips;
- the findings;
- a `review` summary that lists checks as passed, failed, skipped or
  needing artistic review.

`run finish` adds the reference gate. All outputs are static PNG and JSON.
There is no offline viewer yet, so none is linked.

## Review of `d50821b`: lock identity, promotion, occlusion and authority

The review found four gaps. Each now has a test in `reference_v6.rs`. The
evidence lines below are printed by the evidence script.

**Comparing the same fitted lock.**
- The lock now carries a `lockId`: a digest of the manifest digest and, for
  each source, the status, transform, span, tolerance and holdout.
- In the test, one manifest is locked on the fixture and on a trunk whose
  anchors are spaced differently. Both locks have the same manifest digest,
  but the side scales differ (400 against 337.36), and so do the ids.
- `--against` across the two locks is refused ("the earlier comparison used
  another calibration of these references"). A lock edited after writing is
  refused too.
- `reference propose` refuses a `--spec` objective that names a held-out
  view or another lock, and adds the fitted views to a spec that has none.
  It takes automatic variables only from fitted-view findings and reports
  `objectiveViews` (`["side", "top"]`). `optimize` refuses a held-out
  reference objective.

**Current evidence at promotion.**
- Each candidate records the `lockId` and the accepted `baseline` its
  comparison used. `run accept` compares the candidate again if either is
  stale, and keeps the new comparison with it.
- A candidate made before `lock_references` (the broad trunk) has no
  reference entry. `run accept` compares it with the lock and refuses it on
  `front silhouette`.
- B and C are queued on accepted A, where C has the short arm and A is the
  same short arm. After B is accepted, `run accept` on C compares it with B
  and refuses it with a held-out regression.
- `--allow-regression` without a note is refused, and with a note it accepts
  C. On the broad trunk, where a required design check fails,
  `--allow-regression` is still refused.

**Occlusion in calibration and contours.**
- Anchors inside an `ignore` area or outside the `crop` are not used.
  A third anchor displaced into an ignore rectangle leaves the anchor fit
  exactly as with two anchors (scale 400, calibrated) and is listed in
  `ignoredAnchors`. The same anchor unmarked fails calibration (residual
  73.9 px).
- Contour outlines are taken from usable pixels only. A pixel is an outline
  when a usable neighbour is background, so ignore and crop edges are never
  outlines, and ignored pixels are neither queries nor targets.
- In the test, the side reference is drawn without the arch and the model
  keeps it. A second copy of the reference is painted inside an ignore
  rectangle over the arch. Both give the same IoU (0.9337), the same contour
  (p95 51.0 px) and the same pixel counts. Under the previous code the
  painted copy moved p95 to 21.2 px. The test was run against that code and
  failed.
- A view whose whole image is ignored has an `unavailable` contour, and its
  contour check is unevaluated.

**Check availability and source authority.**
- The unevaluated path now uses the same rule as the scored path: only an
  approved design source can require a check. A missing generated image
  whose check is marked required is unevaluated and advisory, and the
  comparison passes.
- `check --references` and `run finish` measure design proportions on the
  recipe build the GLB came from (`design.measuredOn`). A required
  text-only proportion (`withers_height` 0.2338) passes `check --references`
  when it holds and fails it at a target of 0.7338. Before, it could never
  pass delivery.

## Review of `22bf030`: delivery units and the measured build

**Units.**
- A lock now declares its space (`units.space: recipe`): its transforms map
  recipe units to pixels.
- `Subject::from_glb` divides the export's mesh and joints together by the
  `metersPerUnit` in its scene extras, and records the conversion in the
  comparison's `units`.
- A GLB without that record is in unknown units. Every view is unevaluated
  with a `reference.units` error, its required checks do not pass, and
  `reference lock` refuses it. The space is part of the `lockId`.
- In the test, the fixture is exported at `metersPerUnit: 2` against
  references drawn and locked at 400 px per recipe unit:
  - `check --references` passes (side IoU 1.0), and so does the reference
    gate of `run finish`.
  - Without the conversion, the same check fails at side IoU 0.553 and
    front 0.418. The test was run against that code and failed.
  - The same GLB with `metersPerUnit` stripped is unevaluated in every view.

**Measured build.**
- `build_asset` measures design proportions on the delivered asset before
  export scaling, with its own voxel, smoothing and sculpt options, and
  stores them as `restProportions`.
- `check --references` and `run finish` use those values, and
  `design.measuredOn` reads "the delivered build, before export scaling".
- The text-proportion test checks that label and the value.

## Notes

- Region comparison is depth tested, so when one part moves, the visible
  part of a neighbour it covers can also change. After the eye edit, the
  front view also reports arm_L and arm_R "longer along y". The eye has
  stopped covering the top of each arm, and the arm geometry itself is
  unchanged. Those findings name the arm as owner. A reviewer can tell them
  apart because they appear only in the view where the eye overlaps the
  arm, and the eye's own finding is in every view.
- `reference propose` and `optimize` share the search. The `reference`
  metric is named `LOCK#SOURCE` in a study spec, so any study can include it.
- The contact plot uses the recipe's contacts posed through each limb's tip
  bone. Bones named `contact_*` only exist in exports.
- Workspace tests pass. Clippy on gb-tools and gb-cli stops at a deny-level
  `approx_constant` in gb-motion, which comes from an earlier commit. Allowing
  that lint, the new code leaves two index-loop style warnings.
