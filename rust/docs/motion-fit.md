# Fit landmarks to motion

`globberator motion fit RECIPE --observations landmarks.json --out fitted`: numerical draft aid, no image/anatomy inference. One existing direct-rest clip with explicit length, `ground:false`; `tracks:{}` neutral prior. One-shot: selected rotations/root translation; `loop:true`: periodic local rotations, retained journey. Metric grounded clips can fit explicit plant anchors. No inferred contacts, procedural/copy underlay, overlapping driven/chained rotations or partial-clip edits. No rig change or automatic export.

3D: **metres**, `recipeWorld` (+X lateral/+Y up/+Z forward, before floor lift). Explicit positive `scale.metersPerUnit`; for GLB points subtract Y `groundShift * metersPerUnit` (actual build report). Assembles rig once with recipe/default options incl. auto pivots/floor, reuses for fit/candidate (assembled evaluation; mesh cost, no GLB export). Keep later geometry options consistent. Offsets metres in translation-only bind axes, not pixels/anatomical frame; zero observes pivot.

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

## Shared fitting behavior

Missing/null/zero confidence = no target. Confidence 0–1 default 1. Times increasing seconds within clip; `interval` full duration. Select rotations to change; optional one-shot root translation starts zero, ordinary `rootMotion` rows (yaw not edited). Other tracks/independent clips retained. Refuse source used by copy, unsupported contact intent, correction or dynamic/attachment interactions.

Deterministic damped local fit: visible points, constraints, pose/warm priors, robust residuals (`huberM` default .04m; image `huberSigma`), not global temporal solve. Bounds 1–128 samples, 1–32 landmarks, 48 DOFs, max 40 iterations/sample (`iterations` default 24), total skeleton/normal-equation work. Fit large rigs in successive selected groups.

Output `landmark_fit.json`, plus `recipe.json` if selected limits hold on recorded keys/midpoints. Reparse/record candidate for residuals; midpoints interpolated, not measured. Rank/active limits indicate ambiguity, not uniqueness; infeasible point stays residual, no bone stretch. `selectedLimitCheck`: free rotations/resolved limits/axes/reference angles. Generated hinge geometric bend separately (retained translation can affect span); bend without axis unverified. `withinTolerance` ≠ anatomical assessment. Selected rotations require explicit nonzero range/stable reference ([bend limits/planes](rig-controls.md#articulation), [joint constraints](skeleton.md#constraints)). Inspect per-point/time errors, bend direction, exported motion/skin at normal speed.

No visible descendant/off-pivot observation for selected rotation → listed unobserved, original track kept. Root observed only at 0 unchanged. Partial control: no affected positive-confidence point in any view means no interior key; continuous interpolation spans gap, warm history from last observation. Unobserved endpoints retain authored boundary pose/path (root zero locked). Unobserved times per control, gaps not measured residuals; null/zero confidence equivalent.

`loop:true`: `rootTranslation` omitted/false. Time 0 and/or actual end recipeWorld points incl. horizontal lap/yaw; don't wrap endpoints. Shared local endpoint solved against independent baked world/camera transforms. Missing one uses other; both unobserved retain authored boundary, conflicts retain residuals. Continuous quaternion endpoint rotations identical. `periodicBoundary`: coverage, baked local closure, incoming/outgoing parent-local adjacent-key angular velocity vectors, separate retained lap. Finite-frame secants advisory, not exact derivatives/natural motion. Root journey not fitted.

Sparse positional evidence cannot recover hidden twist, long turns or camera motion.

<!-- core-end -->

### Noisy observations and regularization

`poseWeight`/`warmWeight`: authored pose/previous observed correction priors. Metric .0001 (0–1); image 4 (0–100). Raise for weak/noisy evidence. Sample-local, not velocity/global temporal penalty. Report max prior change and peak angular speed at keys/mids.

Reference: rotation radians; root shift multiples of rig reference length (rest skeleton bbox diagonal excl. scene root, or twice largest mapped offset if larger). Metric prior weights × length² against confidence-weighted metre Huber residual. Image dimensionless sigma² cost: 4=.0001/.005², nominal .005 reference-length uncertainty, not inferred camera noise. Sigma/confidence weight data only. Active dynamics refused.

## Calibrated image observations (optional)

Fixed calibrated cameras only, image landmarks instead of 3D (no mixing/fitting camera). Origins/skeleton same `recipeWorld` m. Unit orthogonal right/down/forward, **right × down = forward**; coordinates right/down increasing. Pixel intrinsics perspective `fx,fy,cx,cy` or orthographic `pxPerM:[horizontal,vertical]`, `cx,cy`; each `imageSize:[w,h]`. Both projections fixed positive `nearM` default .0001m. Visible projected joint at/behind near plane invalid; valid starting pose required.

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

`units:"normalized"`: **u/width,v/height**, not NDC/principal-point-relative. Intrinsics and required `sigmaPx` pixels. Named views at common sample times; missing views/landmarks or zero confidence unmeasured. Objective confidence-weighted residual / `sigmaPx`, Huber `huberSigma` default 3 (not `huberM`). Max 4 cameras, 8192 camera-landmark-time slots + work bounds.

Report raw confidence-weighted pixel RMS/max, normalized sigma RMS overall/by view/by landmark, supplied/effective calibration. Local rank ≠ 3D reconstruction: one view can't guarantee depth/twist, even two can degenerate; use independent calibrated views for depth. Zero-weight points excluded from rank/error. Interpolated midpoint targets not measured, unavailable projection per side has null residual/counts/weights; invalid observed-time projection errors. No video decoding/tracking/camera fit/anatomy.

## Fit segment directions without forcing source proportions

Metric 3D differing proportions: map direction between existing landmark mappings; `fitPosition:false` provides axis evidence without chasing absolute source position:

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

Excerpt of metre file: include sampled source points. Chest fits world position; neck/head axes don't impose source lengths. Explicit anatomical mapping/placement/orientation; no skeleton change, source scale or inferred correspondence. Ordinary positions unchanged without `directions`/`fitPosition:false`.

Direction residual (m) = source/posed unit-vector chord difference × `targetRestLeverM`. Weight min endpoint confidence × `weight` default 1 (.001–100). One axis can't determine twist; noncollinear directions/multiple off-pivot points on same rigid bone constrain facing. Direction-only does not chase root positions; authored prior resolves ambiguity.

Max 32 metric directions incl. captures, shared bounds, periodic/grounded okay; no image directions. Missing/null/zero confidence/coincident source unmeasured; zero target direction refused. `directionConstraints`: observed-time angles° (no synthetic mids), lever/weights, length/rest-span, adjacent observed m/s and °/s median/peak interval (no gap bridging). Articulated distance varies; span mismatch alone not infeasible. Excluded positions remain evidence, not zero residuals/outlier rejection.

## Explicit planted contacts (metric grounded clips)

Direct-rest `ground:true`, named `plant`/`release` on actual resolved supports (timing assertion, not location/solve). Observation anchor keyed by **plant op id**, not part/release id:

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

`positionM`: actual sole in **recipeWorld metres**; floor Y = `-groundShift * metersPerUnit` from assembled build, not necessarily 0. Explicit tiny positive clearance (e.g. 10–100µm) within plant height bound; no default offset/tolerance change. Report requested/actual heights/residuals; not whole-skin clearance guarantee. Both `heelM`/`toeM` optional measured anchors at on/above floor heights (rounded feet markers may rise). Sole alone doesn't guarantee flatness/no slip. One reachable anchor per plant until release/end. One-shot optional `rootTranslation:true`, root 0 locked; periodic false/omitted, retain journey exactly. Weight default 100 (1–1000000) scales squared metre residual, no Huber discount. No camera/metric anchor mixture. Contacts-only `landmarks:{},samples:[]`.

Scope: resolved axial heel/toe patches, plant/release ops only, consistent geometry options. Refuse unresolved points, mismatched socket overrides, active dynamics, stretch pulls, spineless typed plants, partial ground intervals.

Solve observed times, plant/release boundaries, baked keys within 128/work bounds. Anchor-only keys borrow neighboring corrections for priors (loop-wrap). Within quarter frame can share observed key; distinct observations and exact boundary checks remain.

`contactConstraints`: height/lateral anchor error/drift at keys/mids/boundaries before/after. Bounds 1% leg length height, 5% lateral drift (also anchor errors). Candidate requires selected limits/original contact checks; optional anchors may fail (`anchorsMet:false`, `candidateSatisfiesContactIntent:false`). Invalid input plant measured internally without check-only ops; all original ops retained and errors reported. No hold past release or guarantee of sole plane/rolling/whole mesh. [Audit](motion-audit.md) export.

### A planted support across a periodic seam

Loop events alternate or one whole-lap plant. Example 1s loop release .2s, plant .7s → hold .7–1.2s. Anchor recipeWorld at **first-lap plant** (.7), not phase zero/root-relative. Initial wrap uses previous-lap anchor minus baked lap translation; end supplied anchor. Shared local solve with actual world endpoints. Intermediate root yaw retained; journey closes height/physical orientation (unwrapped whole turns allowed). Travel needs explicit `rootMotion`; in-place lap zero. Whole-lap fixed contact impossible across nonzero displacement; add real release.

Original plant checks remain. Contact report wrap/worst times unwrapped seconds (e.g. .7–1.2); second-lap markers add measured lap, not double root. Boundary report separates landmarks/contacts, local quaternion closure, adjacent-key secant and retained journey. No inferred gait/plant or periodic root solve; author path.

## Import BVH observations

BVH supplies a source hierarchy and moving positions, not correspondence. Inspect, map explicitly to the target (`rig inspect`), then fit.

```sh
globberator motion bvh-inspect performance.bvh
globberator motion bvh-observations performance.bvh --map map.json --out observations.json
globberator motion fit RECIPE --observations observations.json --out fitted
```

Inspection: numbered nodes (including End Sites), names, parents, rest offsets (**unknown source units**), ordered channels, frame count/time. Span = (frames−1) × frame time. BVH declares neither units nor axes; obtain them from the capture source. Joint/explicit End Site labels ≤1024 bytes.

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
Use inspected numeric joint/End Site IDs, even with duplicate names. `offsetM` is a target bind offset; source Euler angles are not copied.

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
Report includes selected frames and source root displacement.
The canonical fitter retains the direct-rest, joint-limit, periodic and explicit contact scopes above (not automatic root yaw, contacts or correspondence). Residuals may reflect different proportions or unreachable targets.

## Import C3D markers

```sh
globberator motion c3d-inspect markers.c3d
globberator motion c3d-observations markers.c3d --map map.json --out observations.json
```
Then fit the observation file as in [BVH](#import-bvh-observations).

Native Intel/IEEE little-endian C3D: positive scale = signed 16-bit coordinates; negative scale = already scaled 32-bit floats. Validates header, typed point parameters, interleaved analog stride. No analog signal, force plate, event or vendor long-frame decoding; no DEC/VAX, SGI/MIPS or ambiguous segmented labels. Declared nonposition data (angles/forces/moments/powers/scalars/unknown type-group labels) is unsupported, but positional markers in mixed files remain usable. Type groups without label parameters are refused. No runtime dependency; ≤64 MiB.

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

Frame selection, stride, length/retime and sample limits are as for [BVH](#import-bvh-observations). The report also gives original stored times and raw header range, not a per-sample raw-video frame mapping. No interpolation or gap filling.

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
The adapter writes observations without changing inputs.

Format details: [C3D parameter section](https://www.c3d.org/HTML/Documents/theparametersection.htm),
[header](https://www.c3d.org/HTML/Documents/theheadersection.htm),
[integer point records](https://www.c3d.org/HTML/Documents/notesforprogrammersinteger3ddata.htm),
[floating point records](https://www.c3d.org/HTML/Documents/notesforprogrammersfloatingpoint3ddata1.htm),
and [POINT:FRAMES](https://www.c3d.org/HTML/Documents/pointframes1.htm).

## Import animated GLB pivots

```sh
globberator motion glb-capture-inspect source.glb
globberator motion glb-observations source.glb --map map.json --out observations.json
```
Then fit the observation file as in [BVH](#import-bvh-observations).

Samples the existing GLB animation/world-transform evaluator without a renderable scene. Inspection: **original zero-based node IDs**, optional nonunique names, parent IDs, skin membership, indexed clips; key spans from actual sampler inputs, not inferred FPS/accessor min/max. Unsupported clips carry reasons; conversion independently validates selected clip.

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
by its design scale again. Use [explicit source alignment](#import-bvh-observations). Only `frame:"world"` is supported: source root and ancestor translations remain in the world observations. No inferred root, anatomy or correspondence. A source point is a node's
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
continuous clip. The [shared fitting limits](#shared-fitting-behavior) apply. Inspect the actual candidate motion.

See [glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html)
for standard node transforms and sampler conventions.


[Reference overlay](rig-fit.md#review-on-the-reference-image): optionally inspect saved calibrated points on source PNG using recorded camera/exact measured time, without re-fitting. Does not validate depth, skin or natural movement.
