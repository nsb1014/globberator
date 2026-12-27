# Fit landmarks to motion

`globberator motion fit RECIPE --observations landmarks.json --out fitted` is an
optional numerical draft aid. It does not see images or infer anatomy. Fit one
existing direct-rest clip with explicit length and `ground:false`; use
`tracks:{ }` for a neutral prior. One-shots can fit selected rotations and
root translation; `loop:true` fits periodic local rotations only, retaining
the authored scene journey. Metric grounded one-shots and periodic clips can
also fit explicit plant anchors (below). No inferred contacts, procedural/copy underlay,
driven or chained overlapping rotations, or partial-clip edit yet. It never changes the rig or exports animation automatically.

3D observations use **metres**, in `recipeWorld` (+X lateral, +Y up, +Z forward,
before the automatic floor lift). Set explicit positive
`scale.metersPerUnit` in the recipe. To use points from a game GLB, subtract
the actual floor shift from Y first (`groundShift * metersPerUnit` from its build report). Fitting assembles the actual rig once under recipe/default build options,
including automatic pivots and floor alignment, then reuses it for the
fit and recorded candidate. This costs mesh assembly, not another GLB export.
The report identifies this as assembled evaluation. Keep later build geometry options consistent. An offset is in metres in the
bone's translation-only bind axes, not a surface pixel or an anatomical joint
frame. Zero offset observes the joint pivot.

Example (replace names and values with your rig and observations):

```json
{
  "units":"meters", "frame":"recipeWorld", "clip":"gesture",
  "interval":[0,1], "rotations":["shoulder","elbow"],
  "rootTranslation":true,
  "landmarks":{"tip":{"bone":"wrist"},"outer":{"bone":"wrist","offsetM":[0.02,0,0]}},
  "samples":[
    {"time":0,"points":{"tip":{"position":[0.2,0.6,0.1]},"outer":null}},
    {"time":0.65,"points":{"tip":{"position":[0.25,0.45,0.12],"confidence":0.8}}},
    {"time":1,"points":{"tip":{"position":[0.22,0.55,0.18]}}}
  ]
}
```

## Calibrated image observations (optional)

If fixed cameras are already calibrated, supply image landmarks instead of
3D points. Do not mix the two modes or ask the fitter to estimate a camera.
Camera origins and the skeleton are in the same `recipeWorld` metres. The
explicit right/down/forward vectors are unit and mutually perpendicular;
**right × down = forward** (camera looks along forward, image coordinates
increase right and down). Intrinsics are pixels; use perspective `fx`, `fy`
and `cx`, `cy`, or orthographic `pxPerM: [horizontal, vertical]` with
`cx`, `cy`. Every camera declares `imageSize: [width, height]`. This route
uses a fixed positive `nearM` (default 0.0001 m) for both projections.
A visible target whose projected joint is at or behind that plane is
invalid, not a target to silently omit. Supply a valid starting pose.

For example, one camera viewing a known action:

```json
{
  "units":"pixels", "frame":"recipeWorld", "clip":"gesture",
  "interval":[0,1], "rotations":["shoulder","elbow"],
  "landmarks":{"tip":{"bone":"wrist"}},
  "cameras":{
    "front":{"projection":"perspective","imageSize":[1280,720],
      "originM":[0,0,3],"right":[1,0,0],"down":[0,-1,0],"forward":[0,0,-1],
      "fx":900,"fy":900,"cx":640,"cy":360}
  },
  "samples":[
    {"time":0,"views":{"front":{"tip":{"position":[680,180],"sigmaPx":2}}}},
    {"time":0.65,"views":{"front":{"tip":{"position":[700,218],"sigmaPx":3,"confidence":0.8}}}},
    {"time":1,"views":{"front":{"tip":null}}}
  ]
}
```

For `units:"normalized"`, positions are **u/width, v/height**, not NDC or
coordinates centered at the principal point. Intrinsics and required
`sigmaPx` remain pixels. Supply one or more named views at the same sample
time when observed; absent views/landmarks or zero confidence are unmeasured.
The objective is confidence-weighted pixel residual divided by `sigmaPx`,
with Huber threshold `huberSigma` (default 3; not `huberM`).
At most four cameras and 8192 camera-landmark-time slots are allowed, in
addition to the existing total fitting work limits.

The report gives raw confidence-weighted pixel RMS/max and normalized sigma
RMS overall, by view and by landmark, plus the supplied/effective camera
calibration. A local rank estimate is not a 3D reconstruction: a single
view can leave depth and twist unobservable, and even two views can be
degenerate. A low pixel residual in one view does not establish depth; when depth matters, use two independent calibrated views. Zero-weight observations do not count toward rank or error.
Interpolated midpoint pixels are not independently measured targets; an
unavailable before/after projection there is reported separately with null
residual and measured counts/weights for each side. Observed-time invalid
projections are still errors. There is no video decoder, tracking, camera fitting, or automatic anatomy.

## Shared fitting behavior

Missing, null and zero-confidence landmarks carry no target. Confidence is
0–1, default 1. Times are seconds, increasing and inside the clip;
`interval` must currently equal its full duration. Select only rotations
to change; root translation is optional in one-shots, starts at zero, and uses ordinary
`rootMotion` rows (existing yaw travel is not editable by this route).
Unselected direct tracks and other independent clips remain as authored.
A source clip shared by another copy, contact intent, correction rows or
unmodeled dynamic/attachment interactions are refused rather than overwritten.

The deterministic damped fit uses all visible mapped points at each time,
joint constraints, a small authored-pose prior, robust residual weighting
(`huberM` for 3D, default 0.04 m; `huberSigma` for calibrated views), and a warm start from the previous correction.
It is not a global temporal optimizer. It accepts 1–128 samples, 1–32
landmarks, at most 48 selected DOFs (for a larger rig, fit the spine first
and then legs from that editable candidate if useful), up to 40 iterations per sample
(`iterations`, default 24), and limits total skeleton and normal-equation work.

The output directory contains `landmark_fit.json` and, if selected joint
limit checks hold on the recorded keys and midpoints, ordinary
`recipe.json`. The residuals are evaluated by reparsing and recording that
candidate; midpoint targets are interpolated, not independently measured.
Rank estimates and active limits show ambiguity, not proof of a unique
solution. An infeasible landmark remains a residual, not a stretched bone.
`selectedLimitCheck` names free (unconstrained) rotations and resolved
limits, actual resolved axes and reference angles. For a generated hinge,
its sampled geometric bend is reported separately from the local rotation
check: retained translations can affect the physical span. A declared bend
without a resolved axis is unverified, not a passed hinge. `withinTolerance`
is not an anatomical assessment. Every selected rotation needs an explicit nonzero range and stable reference.
Define signed [bend limits and planes](rig-controls.md#articulation)
or [joint constraints](skeleton.md#constraints), and inspect the fitted
bend direction in actual playback rather than relying on a pass.
Inspect error per landmark and time. Confirm actual exported motion and skin,
using ordinary preview, normal-speed playback and full checks before delivery.

Selected rotations with no visible descendant or off-pivot landmark on that
bone are explicitly listed as unobserved and their original tracks are kept
as written. Root translation with observations only at time zero is likewise
left unchanged. For a partially observed control, a time with no affected
positive-confidence point in any calibrated view does not create an interior
key: continuous interpolation spans the gap, with warm history from its last
observation. Unobserved endpoints retain the authored boundary pose or root
path value (root travel at zero stays locked). The report lists unobserved
times per control; these interpolated gaps are not measured residuals. Null
and zero confidence have the same effect.

For `loop:true`, omit `rootTranslation` or set it false. Supply time 0 and/or
the actual end of the clip in recipeWorld, including any authored horizontal
lap displacement and yaw; do not wrap endpoint world positions to the start.
The fitter solves a shared local endpoint pose against both sets of targets
using their independent baked world transforms and camera projections. One
missing endpoint uses the other; a control unobserved at both retains its
authored boundary. Conflicting observations retain their residuals. The
ordinary continuous quaternion track has identical endpoint rotations.
`periodicBoundary` records endpoint coverage, actual baked local quaternion
closure, incoming/outgoing parent-local adjacent-key angular velocity
vectors, and the separate root lap. These finite-frame secants are advisory,
not exact derivatives or a guarantee of natural movement. The root journey
is unchanged, not fitted.

The route does not infer hidden joint rotation, long turns,
or camera motion from sparse positional evidence.

For noisy target points, use the optional `poseWeight` and `warmWeight`.
For **metre observations** they default to 0.0001 each (range 0–1).
For **calibrated image observations** they default to 4 each (range 0–100).
They weight the authored pose and the
previous observed correction of that control, respectively. Rotation differences are in
radians, root translation differences in multiples of the rig reference
length. The fit reports that length in metres (the rest skeleton's
bounding-box diagonal, excluding the scene root, or twice the largest mapped
offset if larger). In metre mode the weights multiply its squared length,
so they scale with the physical rig; the robust data residual is the
confidence-weighted sum of squared metre residuals with Huber falloff.
Image residuals already use sigma-squared cost, so the image prior weights
are dimensionless in that cost. The default 4 is the metre default converted
using a nominal reference uncertainty of 0.005 reference lengths
(0.0001 / 0.005²), not an inferred camera noise estimate. Supplied
`sigmaPx` and confidence weight only the image data; increasing sigma does
not lower its prior penalty. More or more reliable observations can exert
more influence. Increase these weights for noisy or
weakly observed points, or supply a better authored prior; do not mistake a
low point residual for a reliable twist or natural motion. Warm-start
regularization is sample-local, not a velocity penalty or a global temporal
solve. The advisory report measures each fitted bone's maximum change from
the prior and peak angular speeds on the actual recorded local channels
(keys and midpoints); these are measurements, not quality gates.

An ordinary tail's default follow-through is inactive in these neutral
direct-rest clips (including loops). Explicit dynamics that would run
during the selected clip are named and refused rather than ignored.

## Fit segment directions without forcing source proportions

For metric 3D targets whose proportions differ from the capture, explicitly
map a source direction to two existing landmark mappings. Use
`fitPosition:false` on landmarks that supply evidence for a direction but
should not make the target chase their absolute source location. For example:

```json
{
  "landmarks": {
    "chest": {"bone":"chest"},
    "neck": {"bone":"neck","fitPosition":false},
    "head": {"bone":"head","fitPosition":false}
  },
  "directions": {
    "neck_axis": {"from":"chest","to":"neck"},
    "head_axis": {"from":"neck","to":"head","weight":1}
  }
}
```

This is an excerpt of an ordinary metre observation file. Include the named
source points at each sample as usual. The chest still fits an actual world
position; the other points can supply segment directions without imposing
their source lengths on the target. Map the actual anatomical points on
your rig: the placement, orientation and correspondence remain explicit.
This does not change the skeleton, estimate a source scale, or invent a
retargeted correspondence. Without `directions` and `fitPosition:false`,
ordinary position fitting is unchanged.

For each direction the solver measures the two target-rest mapped points'
physical separation as its lever (reported as `targetRestLeverM`).
At each observed time, it compares the actual posed segment's unit vector
with the supplied source unit vector; multiplying their difference by that
lever gives a metre chord residual in the existing robust Huber objective.
The smaller source endpoint confidence times the explicit `weight` (default
1, range 0.001–100) weights that row. This is direction evidence, not a
claim to recover twist or every motion from a single axis. Use noncollinear
directions or point offsets when orientation is weakly observed, and a
reasonable authored prior when ambiguous. Direction differences cancel
common translation; direction-only observations never make the root chase
source positions. Existing root and contact behavior otherwise remains
unchanged.

Missing/null or zero-confidence endpoints and coincident source points
are unmeasured directions, not fabricated directions. A coincident
target-rest pair or invalid target pose direction is refused rather than
normalizing a zero vector. This route accepts up to 32 explicit directions
within the existing sample/solver bounds. It uses metric 3D observations
only (including imported 3D captures), not calibrated image directions.
It also works with the existing periodic and explicit grounded routes,
with shared local endpoint fitting and unchanged plant checks.

`directionConstraints` separately reports measured-time angular errors
in degrees (no synthetic midpoint angle), the metric lever and effective
weights, source segment length ranges/median relative to the target-rest
span, and adjacent positive-confidence observed point speeds (m/s) and
direction angular speeds (degrees/s), including peak time interval and
median. Missing observation gaps are not bridged for input speed. Two
points on one rigid bone have a fixed separation; other articulated
endpoint distances may vary, so a rest-span discrepancy is not by itself
a proof of infeasibility. These are advisory measurements, not new gates
or automatic outlier rejection. Source points excluded from positional
fitting remain visible as supplied evidence; they do not count toward
position residuals or fabricate zero residuals.

## Explicit planted contacts (metric grounded clips)

Use `ground:true` on a direct-rest clip, with existing named
`plant` and `release` ops on actual resolved ground supports. A plant/release
specifies when a support must stay planted; it does not name a place or
solve the pose. Supply the desired place in the observation file, keyed by
that **plant op id**, not a guessed part name or by release id:

```json
{
  "contactAnchors": {
    "left_down": {
      "positionM": [0.12, 0.03, 0.24],
      "heelM": [0.12, 0.03, 0.20],
      "toeM": [0.12, 0.03, 0.28],
      "weight": 100
    }
  }
}
```

The coordinates shown are illustrative. Supply `positionM` for the actual
sole in **recipeWorld metres**, as with other observations. Its Y is normally
the floor in that frame, `-groundShift * metersPerUnit` from the normal
assembled build (not necessarily zero). If a capture needs a tiny positive
contact clearance, supply that height explicitly in Y (for example
10–100 micrometres above the floor), within the existing plant height bound.
No default offset or independent floor tolerance is changed. The report
shows requested and actual sampled heights and residuals; a requested offset
does not guarantee that every skinned vertex clears the floor. `heelM` and `toeM`, if both supplied,
add explicit heel and toe anchors at their intended measured heights (on
or above the floor). Rounded feet may have raised heel/toe markers while
their actual sole is on the floor; do not flatten these points by assumption.
A sole-only anchor does not guarantee the whole patch stays flat or eliminate other contact/slip
issues. Give an anchor for each actual plant event, ending at its release or
the clip end. Choose physically reachable points and joint controls.
For a one-shot, `rootTranslation:true` may also be used, with root still
locked at time zero. For a periodic clip, omit it (or set false); the authored
`rootMotion` journey is retained exactly.
An anchor's weight (default 100, range 1–1000000) scales its squared metric
residual relative to measured landmarks, but never uses Huber outlier
discount. Camera-mode observations and metric contact anchors are not mixed
in this route. Contacts-only fitting can set `landmarks:{},samples:[]`.

The fitter assembles the asset once under recipe/default build options,
since nominal floor and automatic pivots may differ from the real mesh. It uses the existing recorder's sole and actual export
support descriptors; mismatched user socket overrides or unresolved contact
points are refused, not guessed. The initial scope is axial rigs with
genuine heel/toe support patches and only plant/release ops in the selected
clip; other ops, active dynamics, mesh-dependent stretch pulls, spineless
core plant ops and partial ground intervals remain separate.
Keep a build's geometry/scale options consistent when using these coordinates.

The solver includes joint and root controls affecting explicitly anchored
points at plant/release boundaries and baked keys, even where no separate
landmarks were observed. The existing bounded 128-sample/work limits apply
to the combined sample times; shorten the clip or select fewer joints if
refused. At an anchor-only synthetic key, the solver centers pose/warm
priors on the neighboring actual observation's fitted correction (wrapped
across the shared seam for loops), not a new landmark residual or a reset
to the original pose. Fully observed solves are reused. A synthetic event
or baked key within a quarter of the actual frame can share a nearby
authored observation key; distinct observations remain distinct and exact
physical plant/release boundaries remain independently measured.
`contactConstraints` reports actual marker height, lateral anchor
error and lateral drift at baked keys, midpoints and interval boundaries
before and after. The tolerances use the recorder's existing neutral-plant
height (1% of limb length) and lateral drift (5% of limb length); the explicit
world anchor is checked against the same bounds. A candidate is written only
if selected joint limits and the original typed plant checks hold on the
serialized candidate. The optional fit anchors can still be unmet:
`contactConstraints.anchorsMet:false` and
`candidateSatisfiesContactIntent:false` explicitly identify that best-effort
editable draft, with unchanged tolerances and every residual retained. It
can be previewed and adjusted, but is not an accepted or checked delivery.
An invalid initial plant can be diagnosed on an internal copy without the
check-only ops; the input and written candidate retain all original ops.
The report names any existing typed-contact error and the unmet marker
targets rather than inventing success. No contact is held after its release.

These point constraints do not prove whole-mesh floor clearance, natural
motion or rolling-foot dynamics. Review the actual final GLB using
`motion audit`, normal-speed playback and the ordinary final checks.
Existing [scene holds](holds.md) and [motion clear](clear.md) remain useful
for editable fixed grips and later collision corrections; they are not
mandatory steps in this fit.

### A planted support across a periodic seam

A loop's plant and release events must alternate around the lap, or declare
one whole-lap plant. For example, a release at 0.2s followed by a plant at
0.7s in a 1s loop holds the foot from 0.7 through 1.2s. Supply the anchor in
recipeWorld at its **plant in the authored first lap** (0.7s here), not a
phase-zero or root-relative point. At the beginning of that first lap, the
wrapped stance is the previous lap's anchor: subtract the actual baked
root lap translation. At the end, use the supplied anchor. Both actual
world endpoints enter one shared local rotation solve. Intermediate root
yaw is retained; the existing root journey rules require matching final
height and physical orientation (unwrapped yaw may make whole turns).
A traveling loop requires explicit authored `rootMotion`; in-place loops
have zero world lap. A whole-lap stationary contact cannot remain fixed
through a nonzero lap displacement: give it a genuine release interval.

The existing plant check still verifies the original operations. The
contact report's wrapped interval and worst times are unwrapped seconds
(e.g. 0.7–1.2), and actual marker measurements in the second lap add the
measured world lap, not a second root application. The periodic boundary
report separates observed landmarks and contact constraints, measures
local quaternion closure and finite adjacent-key velocity, and records
the separate retained scene journey. No inferred gait or stationary foot
is added. The tool does not solve periodic root travel; author that path.

## Import BVH observations

A BVH capture supplies a source hierarchy and moving joint positions, not a
semantic match to another rig. Inspect it first, then write a small editable
map to your recipe skeleton (see `rig inspect` for target names).

```sh
globberator motion bvh-inspect performance.bvh
globberator motion bvh-observations performance.bvh --map map.json --out observations.json
globberator motion fit RECIPE --observations observations.json --out fitted
```

Inspection lists numbered nodes (including End Sites), names, parents, rest
offsets in **unknown source units**, actual ordered channels, frame count and
frame time. Sample span is (frames−1) × frame time, not frames × frame time.
BVH does not declare units or axis conventions; find these out from the
capture source, rather than assuming centimetres or a particular up axis.
Joint and explicit End Site labels are bounded to 1024 bytes.

Example mapping (adapt source IDs, axes, units and target names):

```json
{
  "source":{
    "metersPerUnit":0.01,"up":"+Y","forward":"+Z","handedness":"right",
    "frame":"world","targetOriginM":[0,0,0]
  },
  "positionChannels":"relative",
  "clip":"gesture","length":1,"rotations":["shoulder","elbow"],"rootTranslation":true,
  "landmarks":{
    "wrist":{"joint":7,"bone":"wrist"},
    "tip":{"joint":8,"bone":"wrist","offsetM":[0.03,0,0]}
  },
  "frames":[0,60],"every":2
}
```

Use signed axes (+X, -X, +Y, -Y, +Z, -Z), orthogonal up and forward;
handedness is `right` or `left` (including the corresponding rotation
sign convention). The adapter performs the source's ordered intrinsic Euler
and translation transforms, including non-root translations, then converts
positions to the fitter's right-handed +Y up, +Z forward metre frame.
Declare `positionChannels:"relative"` if the declared position values
are offsets from rest, or `"absolute"` if they already include the joint
OFFSET (as in the [Blender 4.5 BVH exporter](https://github.com/blender/blender/blob/v4.5.0/scripts/addons_core/io_anim_bvh/export_bvh.py)).
For absolute values the corresponding OFFSET component is subtracted before
applying each position channel in its declared order, preserving any
untranslated axes. If any translated joint has a nonzero OFFSET, a
convention is required; zero-offset translated joints make the two
conventions equivalent. Inspection lists the first-frame channel values
and channel-minus-offset evidence; a moving first frame is not proof of a
convention. No automatic interpretation.
A node ID from inspection identifies a joint or End Site, even with duplicate
names. `offsetM` is a target bone bind offset, not a source offset.
There is no automatic mapping or copying of Euler angles to the target.

`world` retains the source's absolute translation and root travel;
`targetOriginM` is an optional additive metre offset (default zero) for
explicit alignment to the target's recipeWorld coordinates before the
automatic floor lift. `rootRelative` removes the source root's translation
each frame, **not its rotation**, before that same additive offset. Select
`rootTranslation:false` with rootRelative; align target origin explicitly.
It does not silently infer target rest height, scale, or initial pose.

`frames` is an optional inclusive zero-based start/end (default all), at
least two frames. `every` defaults to 1 and selects every Nth frame,
always including the end, without estimating intervening source motion.
The fitter accepts at most 128 samples and 32 landmarks; mapped position and
target offset components must be finite, within ±10000 metres. Start is time zero;
target `length` must match the selected sample span, allowing only a small
clock-precision tolerance (1% of the raw frame step or justified accumulated
printed-clock rounding, at most 10% of a raw step). Within tolerance only
the final target time is snapped to length; the original source times and
snap adjustment are reported. Otherwise require explicit `retime:true`,
which scales all selected times to that length. Optional
`iterations` and `huberM` pass through to the fitter. Capture and map are
read-only and the adapter writes a new ordinary 3D observation JSON.
Inspect the returned source root displacement and selected source frames,
then run the fitter and preview the resulting editable candidate separately.
The fitter still has the direct-rest one-shot, joint-limit, and selected
root-translation (not root yaw) scope above; residuals may reflect different
proportions or impossible targets. No inferred contacts or loop repair.

## Import C3D markers

```sh
globberator motion c3d-inspect markers.c3d
globberator motion c3d-observations markers.c3d --map map.json --out observations.json
globberator motion fit RECIPE --observations observations.json --out fitted
```

This optional native reader supports Intel/IEEE little-endian C3D marker
records (positive scale: signed 16-bit coordinates; negative scale: already
scaled 32-bit floats). It verifies the header, typed point parameters and
interleaved analog stride. It does not decode the analog signals, force
plates, events or vendor long-frame extensions. DEC/VAX, SGI/MIPS and
segmented label layouts that would require guessing marker identity are
unsupported. Declared nonposition data (angles, forces, moments, powers,
scalars or unknown type-group labels) is reported as unsupported and cannot
be mapped as marker coordinates; other positional markers in a mixed file
remain available. A declared type group without its label parameter is
refused rather than guessing which points are positions. No extra runtime dependency; source files are limited to 64 MiB.

Inspection reports the actual `POINT:LABELS`, `POINT:UNITS`, sample rate,
sample span, storage and per-marker valid/missing counts and residual ranges.
The raw header's original frame range is provenance only. Stored frame count
comes from `POINT:FRAMES` (integer or integral float), and the clock from
`POINT:RATE` including fractional rates. Stored sample numbers are 1..N;
the mapping uses zero-based stored indices, **not raw video frame numbers**.

Example (replace marker IDs and bone names from inspection, set actual source
convention and length from the selected sample span):

```json
{
  "source":{
    "metersPerUnit":0.001,"up":"+Z","forward":"+Y","handedness":"right",
    "frame":"world","targetOriginM":[0,0,0]
  },
  "clip":"gesture","length":1,"rotations":["shoulder","elbow"],"rootTranslation":true,
  "landmarks":{
    "wrist":{"marker":7,"bone":"wrist"},
    "outer":{"marker":8,"bone":"wrist","offsetM":[0.03,0,0]}
  },
  "frames":[0,60],"every":2
}
```

Use actual marker IDs even if labels repeat. Signed axes and handedness must
be declared, never inferred. A recognized file unit (mm, cm, m, etc.) must
agree with the explicitly supplied metres-per-unit conversion; unknown unit
text is still reported and needs an explicit conversion. `targetOriginM`
is an additive world alignment before the recipe's automatic floor lift.
C3D markers do not define a source root or its orientation, so only
`frame:"world"` is supported; `rootTranslation` chooses a **target fitter**
control, not an inferred source-root track. No inferred correspondence.

Like BVH, selected frames are explicit and inclusive, with optional stride
and explicit `retime:true` if the clip length differs from the recorded span.
The report carries selected indices, original stored sample times and raw
header range; it does not invent a per-sample raw-video frame mapping. No
interpolation or gap filling. Up to 128 samples and 32 landmarks.

An invalid packed residual word leaves the observation `null`. A valid
packed word with IEEE NaN coordinates is also missing; inspection and
mapping count packed-word and NaN missingness separately. Infinity with a
valid packed word is malformed and refused. Zero residual with finite
coordinates is a valid (possibly processed) point. Valid markers receive
confidence 1, not an inferred probability from residual or camera mask.
Residual magnitudes in file units use the low unsigned byte times
`abs(POINT:SCALE)`; the full signed packed word determines missingness.
The selected marker report includes coverage and residual ranges in source
units and metres. Missing or uncertain motion remains a fitter limitation.
The adapter writes only a new canonical observation file and preserves the
capture and map. Preview/verify the resulting direct-rest fitted clip as
usual.

Format details: [C3D parameter section](https://www.c3d.org/HTML/Documents/theparametersection.htm),
[header](https://www.c3d.org/HTML/Documents/theheadersection.htm),
[integer point records](https://www.c3d.org/HTML/Documents/notesforprogrammersinteger3ddata.htm),
[floating point records](https://www.c3d.org/HTML/Documents/notesforprogrammersfloatingpoint3ddata1.htm),
and [POINT:FRAMES](https://www.c3d.org/HTML/Documents/pointframes1.htm).

## Import animated GLB pivots

```sh
globberator motion glb-capture-inspect source.glb
globberator motion glb-observations source.glb --map map.json --out observations.json
globberator motion fit RECIPE --observations observations.json --out fitted
```

This optional adapter samples the existing GLB animation/world-transform
evaluator without loading a renderable scene. Inspection lists **original
zero-based node IDs**, optional names (not unique), parent IDs, skin
membership and indexed source clips. Key spans come from actual sampler
input values, not guessed frame rates or accessor min/max metadata.
Inspection marks unsupported clips with their reason; conversion validates
the explicitly selected one independently.

Example mapping (replace IDs, clip names and source times from inspection):

```json
{
  "source":{
    "metersPerUnit":1,"up":"+Y","forward":"+Z","handedness":"right",
    "frame":"world","targetOriginM":[0,0,0]
  },
  "animation":0,"clip":"gesture","length":1,
  "rotations":["shoulder","elbow"],"rootTranslation":true,
  "landmarks":{
    "tip":{"node":7,"bone":"wrist"},
    "center":{"node":8,"bone":"chest"}
  },
  "sourceInterval":[2,3],"sourceTimes":[2,2.25,2.5,3]
}
```

Use index identity for both source animations and nodes, including duplicate
or absent names. Source GLB world positions are already **metres**; declare
`metersPerUnit:1` and do not multiply a Globberator export's world positions
by its design scale again. Signed source axes and optional additive
`targetOriginM` are explicit alignment, before the target recipe's automatic
floor lift. Only `frame:"world"` is supported: source root and ancestor
translations remain in the world observations. The adapter does not infer a
source root, anatomy or target correspondence. A source point is a node's
world **pivot**, not a skinned vertex; optional `offsetM` is the existing
target bone bind offset.

By default select the union of the actual channel key times, including the
earliest key and latest key (even if the first time is not zero). Optional
`sourceInterval` trims within those bounds; its endpoints are included.
`every` selects every Nth union key, always including the final endpoint.
Alternatively give explicit increasing absolute `sourceTimes` including
both selected endpoints, without stride. Use those to observe between keys.
At most 128 samples and 32 landmarks; excessive key unions require
explicit times, trim, or stride rather than silently downsampling. The
target interval begins at zero and preserves the selected source span
unless `retime:true` explicitly rescales times to target `length`.
As with the frame-based formats, a small source-clock precision mismatch
may snap only the final target time (bounded by 10% of the smallest relevant
raw/sample interval); actual source times and the adjustment are reported.
There is no hidden loop or inserted zero-time prefix. The report preserves
source interval, actual source times, and chosen animation/node IDs.

Supported source subset: embedded glTF 2.0 GLB, finite static TRS/affine
matrix, single-parent acyclic node hierarchy, and ordinary FLOAT dense
contiguous LINEAR, STEP and CUBICSPLINE animation samplers with valid finite
strictly increasing nonnegative input times and output shapes. Static matrix
parents and animated scales are supported; animated matrix nodes, sparse or
strided animation accessors, external buffers, compression and unsupported
transform/animation extensions are refused. File size (64 MiB), JSON size,
node depth/count, key/value counts and selected sampling work are bounded.
Geometry and textures are not decoded. Morph weight channels have their
counts/values checked but are ignored when computing node pivots; this does
not capture surface or morph motion. A zero or non-finite evaluated cubic
rotation at a requested sample is refused, not silently replaced by an
identity rotation; this is sampled validation, not proof of the entire
continuous clip. The ordinary direct-rest landmark
fitter and its limits remain unchanged. Inspect the actual candidate motion
separately.

See [glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html)
for standard node transforms and sampler conventions.


To inspect saved calibrated image points on the actual source PNG, see
[reference overlay](rig-fit.md#review-on-the-reference-image). It uses the
recorded camera and exact measured time without re-fitting; it is optional
and does not validate depth, skin or natural movement.
