# Fit 3D landmarks to motion

`globberator motion fit RECIPE --observations landmarks.json --out fitted` is an
optional numerical draft aid. It does not see images or infer anatomy. Fit one
existing direct-rest one-shot with explicit length and `ground:false`; use
`tracks:{ }` for a neutral prior. No contact-aware solve, procedural/copy
underlay, driven or chained overlapping rotations, loops, or partial-clip edit
yet. It never changes the rig or exports animation automatically.

Observations use **metres**, in `recipeWorld` (+X lateral, +Y up, +Z forward,
before the automatic floor lift). Set explicit positive
`scale.metersPerUnit` in the recipe. To use points from a game GLB, subtract
the actual floor shift from Y first (`groundShift * metersPerUnit` from its build report). Fitting uses a draft rig; exported
auto pivots and floor alignment may differ. An offset is in metres in the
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

Missing, null and zero-confidence landmarks carry no target. Confidence is
0–1, default 1. Times are seconds, increasing and inside the clip;
`interval` must currently equal its full duration. Select only rotations
to change; root translation is optional, starts at zero, and uses ordinary
`rootMotion` rows (existing yaw travel is not editable by this route).
Unselected direct tracks and other independent clips remain as authored.
A source clip shared by another copy, contact intent, correction rows or
unmodeled dynamic/attachment interactions are refused rather than overwritten.

The deterministic damped fit uses all visible mapped points at each time,
joint constraints, a small authored-pose prior, robust residual weighting
(`huberM`, default 0.04 m), and a warm start from the previous correction.
It is not a global temporal optimizer. It accepts 1–128 samples, 1–32
landmarks, at most 48 selected DOFs, up to 40 iterations per sample
(`iterations`, default 24), and limits total skeleton and normal-equation work.

The output directory contains `landmark_fit.json` and, if selected joint
limit checks hold on the recorded draft keys and midpoints, ordinary
`recipe.json`. The residuals are evaluated by reparsing and recording that
candidate; midpoint targets are interpolated, not independently measured.
Rank estimates and active limits show ambiguity, not proof of a unique
solution. An infeasible landmark remains a residual, not a stretched bone.
Inspect error per landmark and time. Confirm actual exported motion and skin,
using ordinary preview, normal-speed playback and full checks before delivery.

Selected rotations with no visible descendant or off-pivot landmark on that
bone are explicitly listed as unobserved and their original tracks are kept
as written. Root translation with observations only at time zero is likewise
left unchanged. For a partially observed control, a time with no affected
positive-confidence point does not create an interior key: continuous
interpolation spans the gap, with warm history from its last observation.
Unobserved endpoints retain the authored boundary pose or root path value
(root travel at zero stays locked). The report lists unobserved times per
control; these interpolated gaps are not measured residuals. Null and zero
confidence have the same effect. The route does not infer hidden joint rotation, long turns,
or camera motion from sparse positional evidence.

For noisy target points, use the optional `poseWeight` and `warmWeight`
(default 0.0001 each, range 0–1). They weight the authored pose and the
previous observed correction of that control, respectively. Rotation differences are in
radians, root translation differences in multiples of the rig reference
length. The fit reports that length in metres (the rest skeleton's
bounding-box diagonal, excluding the scene root, or twice the largest mapped
offset if larger). The weights multiply its squared length, so they scale
with the physical rig; the robust data residual is the confidence-weighted
sum of squared metre residuals with Huber falloff. More or more reliable
observations can exert more influence. Increase these weights for noisy or
weakly observed points, or supply a better authored prior; do not mistake a
low point residual for a reliable twist or natural motion. Warm-start
regularization is sample-local, not a velocity penalty or a global temporal
solve. The advisory report measures each fitted bone's maximum change from
the prior and peak angular speeds on the actual recorded local channels
(keys and midpoints); these are measurements, not quality gates.

An ordinary tail's default follow-through is inactive in this direct
one-shot route and does not block fitting. Explicit dynamics that would
run during this one-shot are named and refused rather than ignored.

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
target `length` must equal selected sample span unless `retime:true` is
explicit, in which case selected times scale to that length. Optional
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

An invalid packed residual word leaves the observation `null`; even zero
residual is a valid (possibly processed) point. Valid markers receive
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
