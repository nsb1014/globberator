# Fit landmarks to motion

`globberator motion fit RECIPE --observations landmarks.json --out fitted`

Fit one existing direct-rest clip with explicit length and `ground:false` (`tracks:{}` gives a neutral prior). A one-shot fits selected rotations and root translation. A loop fits periodic local rotations and retains its journey. Metric grounded clips can use explicit plant anchors (below).

The fitter does not infer contact, image features or anatomy. It does not support underlays, copies, overlapping driven or chained tracks, partial edits, rig changes or automatic export.

3D observations use **metres** in `recipeWorld` (+X lateral, +Y up, +Z forward), before floor lift. A positive `scale.metersPerUnit` is required. To use GLB points, subtract `groundShift × scale` from Y (see build report). The assembled rig, including automatic pivots and floor, is reused for the fit and candidate. Use matching geometry options. `offsetM` uses translation-only bind axes, not anatomical axes or pixels. Zero observes the pivot.

```json
{"units":"meters","frame":"recipeWorld","clip":"gesture","interval":[0,1],
 "rotations":["shoulder","elbow"],"rootTranslation":true,
 "landmarks":{"tip":{"bone":"wrist"},"outer":{"bone":"wrist","offsetM":[0.02,0,0]}},
 "samples":[{"time":0,"points":{"tip":{"position":[0.2,0.6,0.1]},"outer":null}},
 {"time":0.65,"points":{"tip":{"position":[0.25,0.45,0.12],"confidence":0.8}}},
 {"time":1,"points":{"tip":{"position":[0.22,0.55,0.18]}}}]}
```

## Shared fitting behavior

Missing or null points, and points with zero confidence, have no target. `confidence` is 0–1 (default 1). Sample times increase in seconds and interval covers the whole clip. Only selected tracks change. A one-shot with `rootTranslation` starts at zero; the `rootMotion` yaw is retained. Other tracks and clips are unchanged. The fitter refuses a source used by a copy, unsupported contact, or interactions with corrections, dynamics or attachments.

The deterministic damped solver uses sample-local constraints, pose and warm priors, and Huber residuals (`huberM` defaults to 0.04 m, or use `huberSigma` for images). It is not a global temporal solve. Bounds: 1–128 samples, 1–32 landmarks, 48 degrees of freedom, `iterations` default 24 and maximum 40 per sample. Skeleton and normal-equation work are limited.

Output is `landmark_fit.json`, plus `recipe.json` if selected limits hold at saved keys and midpoints. Candidate residuals use the reparsed recipe. Midpoints are interpolated, not measured. Rank and active limits indicate ambiguity, not uniqueness. An infeasible target leaves a residual; bones do not stretch. `selectedLimitCheck` reports free or resolved ranges, axes and reference angles. Generated hinge geometric bend is measured separately because translation can change span. A hinge without an axis is unverified. `withinTolerance` is not an anatomical assessment. Selected rotations need an explicit nonzero range and stable reference ([articulation](rig-controls.md#articulation), [constraints](skeleton.md#constraints)).

A selected rotation with no visible descendant or off-pivot observation is listed as unobserved; its original track remains. A root observed only at time zero is unchanged. If no affected point has positive confidence, no interior key is written. Interpolation spans the gap and warm history comes from the last observation. Unobserved endpoints retain authored boundary pose or path; the root at zero remains locked. Gaps are unmeasured per control.

For `loop:true`, omit rootTranslation or set it to false. Supply independent recipeWorld or camera observations at time zero and at the actual end, including lap travel and yaw; do not wrap the points. The endpoints share a local quaternion solution. One missing endpoint uses the other; both missing retain the authored boundary. Conflicts leave residuals.

`periodicBoundary` reports coverage, local closure, incoming and outgoing parent-local angular velocity vectors between adjacent keys, and the retained lap separately. These finite-frame secants are not exact derivatives. The root journey is not fitted. Sparse position observations cannot identify hidden twist, long turns or camera motion.

<!-- core-end -->

### Noisy observations and regularization

`poseWeight` and `warmWeight` set the authored-pose and previous-observation priors. Metric defaults are 0.0001 (range 0–1); image defaults are 4 (range 0–100). They apply per sample, not as a global velocity penalty. The report gives maximum prior change and peak angular speed at keys and midpoints.

The rotation reference is radians. Root shift is expressed in rig reference lengths: the rest skeleton bounding-box diagonal excluding scene root, or twice the largest mapped offset, whichever is larger. Metric prior weights are multiplied by length squared against confidence-weighted metre Huber residuals. Image cost is dimensionless sigma-squared: 4 = 0.0001 / 0.005², corresponding to nominal uncertainty of 0.005 reference lengths, not measured camera noise. Sigma and confidence weight data only. Active dynamics are refused.

## Calibrated image observations (optional)

Use fixed calibrated cameras. There is no 3D/image mixture or camera fitting. Origins use recipeWorld metres. Right, down and forward are orthogonal unit vectors with right × down = forward; image coordinates increase right and down.

Each camera has `imageSize:[w,h]`. A perspective camera has fx,fy,cx,cy. An orthographic camera has pxPerM:[horizontal,vertical],cx,cy. Both have a fixed positive nearM (default 0.0001 m). A visible point at or behind the near plane is invalid; the starting pose must be valid.

```json
{"units":"pixels","frame":"recipeWorld","clip":"gesture","interval":[0,1],
 "rotations":["shoulder","elbow"],"landmarks":{"tip":{"bone":"wrist"}},
 "cameras":{"front":{"projection":"perspective","imageSize":[1280,720],
 "originM":[0,0,3],"right":[1,0,0],"down":[0,-1,0],"forward":[0,0,-1],
 "fx":900,"fy":900,"cx":640,"cy":360}},
 "samples":[{"time":0,"views":{"front":{"tip":{"position":[680,180],"sigmaPx":2}}}},
 {"time":0.65,"views":{"front":{"tip":{"position":[700,218],"sigmaPx":3,"confidence":0.8}}}},
 {"time":1,"views":{"front":{"tip":null}}}]}
```

`units:"normalized"` means u/width and v/height, not normalized device coordinates or coordinates relative to principal point. Intrinsics and required `sigmaPx` still use pixels. Named views share sample times; missing views or points and zero confidence are unmeasured.

The confidence-weighted objective uses residual divided by sigmaPx and `huberSigma` (default 3), not huberM. Bounds: 4 cameras, 8192 camera-landmark-time slots, plus work limits.

The report gives confidence-weighted raw pixel RMS and maximum, normalized sigma RMS overall and per view and landmark, and supplied and effective calibration. Rank does not establish depth or twist; even two views may degenerate. Zero weight is excluded. Interpolated midpoint targets are not measured; an unavailable projection has null residual, count and weight. Invalid observed-time projections are errors. There is no video decoding, tracking or anatomy inference.

## Fit segment directions without forcing source proportions

Metric directions use mapped landmarks. `fitPosition:false` avoids fitting absolute source positions and lengths.

```json
"landmarks":{"chest":{"bone":"chest"},"neck":{"bone":"neck","fitPosition":false},"head":{"bone":"head","fitPosition":false}},
"directions":{"neck_axis":{"from":"chest","to":"neck"},"head_axis":{"from":"neck","to":"head","weight":1}}
```

Include sampled positions. This does not change scale, correspondence or rig. Position fitting remains the default.

The direction residual in metres is the unit-vector chord difference multiplied by `targetRestLeverM`. The weight is the minimum endpoint confidence times `weight` (default 1, range 0.001–100). One axis cannot determine twist; noncollinear directions or off-pivot points on one bone can constrain facing. Direction-only fitting does not chase root positions; the prior resolves ambiguity.

Up to 32 metric directions are allowed, including captures. Periodic and grounded fitting are supported, but image directions are not. Missing, null, zero-confidence or coincident source points are unmeasured. A zero target direction is refused.

`directionConstraints` reports angles in degrees at observed times only, lever and weights, length and rest span, and median and peak speeds in m/s and degrees/s for adjacent observations, without bridging gaps. An articulated span mismatch alone is not infeasible. Excluded positions remain evidence, not zero residuals or outliers.

## Explicit planted contacts (metric grounded clips)

Use direct-rest `ground:true` and named plant/release ops on resolved supports. An anchor is keyed by **plant op id**, not by part or release ID.

```json
"contactAnchors":{"left_down":{"positionM":[0.12,0.03,0.24],"heelM":[0.12,0.03,0.20],"toeM":[0.12,0.03,0.28],"weight":100}}
```

`positionM` gives the sole in recipeWorld metres, where floor Y equals negative groundShift times metersPerUnit. A tiny explicit clearance (10–100µm) must be within the plant bound; no automatic offset or tolerance change occurs. Optionally supply both heelM and toeM on or above the floor (rounded markers may rise). A sole anchor alone does not ensure flatness or no slip. Use one anchor per plant until release or end. For one-shots, rootTranslation may be true (time zero remains locked); a loop uses false and retains its path.

`weight` defaults to 100 (range 1–1000000), scaling squared metre residual without Huber discount. Image observations cannot be mixed with metric anchors. Contacts-only fits use `landmarks:{}` and `samples:[]`.

Only axial heel/toe patches, plant/release ops and matching geometry are supported. Unresolved points, mismatched socket overrides, dynamics, stretch pulls, spineless plants and partial ground intervals are refused.

The solver uses observations, plant/release boundaries and intervening baked planted keys, within 128 samples and work limits. Anchor-only keys borrow neighbouring corrections, including at a loop seam. A boundary within a quarter frame can share an observed key; distinct observations and exact boundary checks remain.

`contactConstraints` gives height and lateral anchor error and drift at keys, midpoints and boundaries, before and after. Height is limited to 1% of leg length and lateral drift to 5%, including anchor errors. The candidate must pass selected limits and original contact checks; optional anchors may still fail (`anchorsMet:false`, `candidateSatisfiesContactIntent:false`). Invalid input plants are measured internally without check-only ops, but original ops are retained and their errors reported. There is no hold past release or guarantee of sole plane, roll or whole-skin clearance.

### A planted support across a periodic seam

For a 1-second loop with release at 0.2 and plant at 0.7, the plant lasts 0.7–1.2 seconds. Events alternate, or one plant covers a whole lap. Supply the anchor in recipeWorld at the first-lap plant (0.7), not phase zero or relative to root. The start uses the previous-lap anchor minus baked lap translation; the end uses the supplied anchor. Endpoints share a local solve using actual world positions.

Root yaw is retained; height and physical orientation close, allowing unwrapped whole turns. Travel requires explicit rootMotion; in-place motion has zero lap displacement. A whole-lap fixed plant cannot support nonzero displacement.

Original checks remain. Wrap and worst times are unwrapped seconds; second-lap markers add measured lap travel, not doubled root. The boundary report separates landmarks and contacts, local quaternion closure, adjacent-key secants and retained journey. The fitter does not infer gait or solve periodic root motion.

## Import BVH observations

```sh
globberator motion bvh-inspect performance.bvh
globberator motion bvh-observations performance.bvh --map map.json --out observations.json
globberator motion fit RECIPE --observations observations.json --out fitted
```

Inspection lists numeric nodes including End Sites, names, parents, rest offsets in **unknown source units**, ordered channels, frame count and step. Span is (frames − 1) × step. BVH declares neither units nor axes; source convention is required. Labels can be at most 1024 bytes.

```json
{"source":{"metersPerUnit":0.01,"up":"+Y","forward":"+Z","handedness":"right","frame":"world","targetOriginM":[0,0,0]},
 "positionChannels":"relative","clip":"gesture","length":1,
 "rotations":["shoulder","elbow"],"rootTranslation":true,
 "landmarks":{"wrist":{"joint":7,"bone":"wrist"},"tip":{"joint":8,"bone":"wrist","offsetM":[0.03,0,0]}},
 "frames":[0,60],"every":2}
```

Declare orthogonal signed axes (+X,-X,+Y,-Y,+Z,-Z) and right or left handedness, including rotation sign. The adapter applies ordered intrinsic Euler and translation transforms, including non-root translations, then converts to right-handed +Y up and +Z forward metres.

`positionChannels:"relative"` means offsets from rest; `"absolute"` means values include the joint OFFSET ([Blender 4.5 exporter](https://github.com/blender/blender/blob/v4.5.0/scripts/addons_core/io_anim_bvh/export_bvh.py)). For absolute, subtract the matching OFFSET component before each ordered channel, preserving untranslated axes. A convention is required if a translated joint has a nonzero OFFSET; otherwise they are equivalent. Inspection gives first-frame values and channel-minus-offset evidence, not proof of convention. Use numeric joint or End Site IDs even if names repeat. `offsetM` is the target bind offset; no source rotation is copied.

`world` retains absolute translation and travel. `targetOriginM` is an additive metre offset before floor lift (default zero). `rootRelative` removes the source root's translation, not its rotation, then applies that offset; set rootTranslation:false. There is no inferred rest height, scale or initial pose.

`frames` is an inclusive zero-based [start,end], default all, with at least two frames. `every` defaults to 1 and selects a stride including the end, without interpolation. Bounds are 128 samples and 32 landmarks; mapped point and target offset components must be finite and within ±10000 m.

Target starts at zero and length must match sample span within 1% of raw step or justified accumulated printed rounding (at most 10% of raw step). Only the final time is snapped, and original times and adjustment are reported. Otherwise `retime:true` scales all times. `iterations` and `huberM` pass through.

Input is read-only; output is a new standard 3D observation JSON. The report lists frames and source root displacement. Shared fitting scopes apply, without automatic yaw, contacts or correspondence.

## Import C3D markers

```sh
globberator motion c3d-inspect markers.c3d
globberator motion c3d-observations markers.c3d --map map.json --out observations.json
```

Then fit as for [BVH](#import-bvh-observations). Intel/IEEE little-endian C3D is supported. Positive scale means signed 16-bit coordinates; negative means already scaled 32-bit floats. It validates the header, typed point parameters and interleaved analog stride. Analog, force plates, events, vendor long-frame data, DEC/VAX, SGI/MIPS and ambiguous segmented labels are unsupported.

Nonposition groups (angles, forces, moments, powers, scalars and unknown types) are unsupported, but positional markers in mixed files remain usable. Type groups without label parameters are refused. There is no runtime dependency; file limit is 64 MiB.

Inspection gives POINT:LABELS, POINT:UNITS, rate, span, storage, and each marker's valid and missing counts and residual range. The original header frame range is provenance only. Stored count comes from POINT:FRAMES (integer or integral float), with clock from POINT:RATE, including fractional rates. Stored samples are numbered 1..N; the map uses zero-based stored indices, not raw video frame numbers.

```json
{"source":{"metersPerUnit":0.001,"up":"+Z","forward":"+Y","handedness":"right","frame":"world","targetOriginM":[0,0,0]},
 "clip":"gesture","length":1,"rotations":["shoulder","elbow"],"rootTranslation":true,
 "landmarks":{"wrist":{"marker":7,"bone":"wrist"},"outer":{"marker":8,"bone":"wrist","offsetM":[0.03,0,0]}},
 "frames":[0,60],"every":2}
```

Use marker IDs even if labels repeat. Declare signed axes and handedness. Recognized POINT:UNITS must match the conversion; unknown units are reported and still need explicit conversion. targetOriginM is additive before floor lift. Only frame:"world" is supported; there is no source root. rootTranslation controls only the target. Correspondence is not inferred.

[BVH](#import-bvh-observations) frame selection, stride, retiming, length and bounds apply. The report gives stored times and header range, not a mapping to raw video frames. No interpolation or gap filling.

An invalid packed residual word gives null. A valid packed word with IEEE NaN coordinates is also missing, but counted separately. Infinity with a valid word is refused. Zero residual with finite coordinates is valid. Confidence is 1, not a probability inferred from residual or camera mask. Residual is the low unsigned byte times abs(POINT:SCALE); the full signed packed word determines missingness. The report gives selected coverage and residual range in source units and metres. Input is read-only.

[Format](https://www.c3d.org/HTML/Documents/theparametersection.htm), [header](https://www.c3d.org/HTML/Documents/theheadersection.htm), [integer points](https://www.c3d.org/HTML/Documents/notesforprogrammersinteger3ddata.htm), [floating point records](https://www.c3d.org/HTML/Documents/notesforprogrammersfloatingpoint3ddata1.htm), [POINT:FRAMES](https://www.c3d.org/HTML/Documents/pointframes1.htm).

## Import animated GLB pivots

```sh
globberator motion glb-capture-inspect source.glb
globberator motion glb-observations source.glb --map map.json --out observations.json
```

Then fit as for [BVH](#import-bvh-observations). The adapter uses the existing animation and world-transform evaluator, without a renderable scene. Inspection lists original zero-based node IDs, optional duplicate or absent names, parents, skin membership and indexed clips. The span comes from actual sampler keys, not frame rate or accessor min/max. Unsupported reasons are reported; conversion validates the chosen clip independently.

```json
{"source":{"metersPerUnit":1,"up":"+Y","forward":"+Z","handedness":"right","frame":"world","targetOriginM":[0,0,0]},
 "animation":0,"clip":"gesture","length":1,"rotations":["shoulder","elbow"],"rootTranslation":true,
 "landmarks":{"tip":{"node":7,"bone":"wrist"},"center":{"node":8,"bone":"chest"}},
 "sourceInterval":[2,3],"sourceTimes":[2,2.25,2.5,3]}
```

Use index identity for animation and node. GLB world coordinates are already **metres**; set metersPerUnit:1 and do not multiply by design scale. Use [explicit alignment](#import-bvh-observations). Only `frame:"world"` is supported, retaining root and ancestor transforms. Root, anatomy and correspondence are not inferred. A node's world pivot is not a skinned vertex; `offsetM` applies to the target bind point.

By default, select the union of actual channel times including first and last, even if the first time is nonzero. `sourceInterval` trims within bounds including endpoints. `every` selects a stride including the end. Alternatively supply increasing absolute `sourceTimes` including both bounds; intermediate samples are allowed. Bounds are 128 samples and 32 landmarks; an excessive union needs explicit selection, not silent downsampling.

Target starts at zero and preserves the span unless `retime:true` scales it to length. Clock precision may snap only the final time, up to 10% of the smallest relevant raw or sample interval. The report gives actual times, adjustment, interval and chosen animation and node IDs. There is no implicit looping or inserted zero prefix.

Supported source subset: embedded glTF 2 GLB, finite static TRS or affine matrix, single-parent acyclic nodes, and dense contiguous FLOAT LINEAR, STEP or CUBICSPLINE animation with finite strictly increasing nonnegative inputs and valid output shapes. Static matrix parents and animated scales are allowed. Animated matrix nodes, sparse or strided animation, external buffers, compression and unsupported transform or animation extensions are refused. File size is bounded at 64 MiB, with limits on JSON, nodes, depth, key and value counts and sampling work.

Geometry and textures are not decoded. Morph weight counts and values are validated but ignored when computing pivots, so this is not surface capture. A zero or nonfinite evaluated cubic rotation at a requested sample is refused rather than replaced with identity. This is not continuous validation. [Shared fitting limits](#shared-fitting-behavior) apply.

See the [glTF2 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html). [Reference overlay](rig-fit.md#review-on-the-reference-image) shows saved calibrated points on PNG at recorded camera and time without refitting; it does not validate depth or skin.
