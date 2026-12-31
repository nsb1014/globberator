# Fit landmarks to motion

`globberator motion fit RECIPE --observations landmarks.json --out fitted`: One existing direct-rest clip with explicit length and `ground:false` (`tracks:{}` neutral); one-shot selected rotations/root translation, loop periodic local rotations retains journey; metric grounded explicit plant anchors below. No inferred contact/image/anatomy, underlay/copy, overlapping driven/chained tracks, partial edits, rig change/export.
3D **metres**, recipeWorld +X lateral/+Y up/+Z forward before floor lift; positive scale.metersPerUnit required. GLB points subtract Y groundShift × scale (build report). Assembled rig once incl auto pivots/floor, reused for fit/candidate; match geometry options. offsetM translation-only bind axes (not anatomical/pixels); zero pivot.

```json
{"units":"meters","frame":"recipeWorld","clip":"gesture","interval":[0,1],
 "rotations":["shoulder","elbow"],"rootTranslation":true,
 "landmarks":{"tip":{"bone":"wrist"},"outer":{"bone":"wrist","offsetM":[0.02,0,0]}},
 "samples":[{"time":0,"points":{"tip":{"position":[0.2,0.6,0.1]},"outer":null}},
 {"time":0.65,"points":{"tip":{"position":[0.25,0.45,0.12],"confidence":0.8}}},
 {"time":1,"points":{"tip":{"position":[0.22,0.55,0.18]}}}]}
```

## Shared fitting behavior

Missing/null/confidence0 no target, `confidence` 0–1, default 1; increasing seconds, interval whole clip. Selected tracks only; `rootTranslation` one-shot zero start, `rootMotion` yaw retained; other tracks/clips unchanged. Refuse source used by copy, unsupported contact/correction/dynamic/attachment interactions.
Deterministic damped sample-local constraints/pose/warm priors/Huber (huberM=.04m or huberSigma image), not global temporal. 1–128 samples, 1–32 landmarks, 48 DOFs; `iterations` default 24, max 40/sample, skeleton/normal-equation work bound.
Output landmark_fit.json, recipe.json if selected limits at saved keys/mids. Reparse candidate; mids interpolated not measured. Rank/active limits=ambiguity not uniqueness, no bone stretch. selectedLimitCheck free/resolved ranges/axes/reference; generated hinge geometric bend separately (translations alter span), no axis unverified. withinTolerance not anatomical. Explicit nonzero range/stable reference ([articulation](rig-controls.md#articulation), [constraints](skeleton.md#constraints)).
No visible descendant/off-pivot for selected rotation → unobserved, original track retained. Root only observed at 0 unchanged. No affected positive-weight point means no interior key; interpolation spans gap, warm history last observed; unobserved endpoints authored boundary pose/path, root0 locked. Gaps unmeasured per control.
loop:true rootTranslation absent/false; independent recipeWorld or camera transforms at 0/actual end incl lap/yaw (don't wrap points), shared local quaternion endpoint. Missing one uses other, both absent authored boundary, conflict residual. periodicBoundary coverage/local closure/adjacent incoming-outgoing parent-local angular velocity secants/separate retained lap; secants not exact derivative; root journey not fit. Hidden twist/long turns/camera motion not identifiable.

<!-- core-end -->

### Noisy observations and regularization

`poseWeight`/`warmWeight`: authored/previous observed prior; metric default .0001 (0–1), image default 4 (0–100); sample-local, no global velocity penalty. Report max prior change and peak angular speed keys/mids. Rotation radians, root shift rig reference length (rest skeleton bbox diagonal excluding scene root or twice largest offset). Metric weights × length² against confidence-weighted metre Huber; image sigma² dimensionless 4=.0001/.005² for nominal .005 reference-length uncertainty (not measured camera noise). Sigma/confidence data only. Active dynamics refused.

## Calibrated image observations (optional)

Fixed cameras, no 3D/2D mix or camera fit. Origins recipeWorld m; orthogonal unit right/down/forward, right × down = forward; increasing right/down. imageSize:[w,h]; perspective fx,fy,cx,cy or orthographic pxPerM:[horizontal,vertical],cx,cy. Fixed positive nearM default .0001m; observed at/behind near invalid, starting pose valid.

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

units:"normalized" = u/width,v/height (not NDC/principal-relative); intrinsics/required sigmaPx pixels. Named views common times, missing/zero confidence unmeasured. Confidence weighted residual/sigmaPx, huberSigma=3 not huberM. Max 4 cameras, 8192 camera-landmark-time slots plus work bound. Report confidence-weighted raw pixel RMS/max, normalized sigma RMS overall/view/landmark, supplied/effective calibration. Rank ≠ depth/twist reconstruction (even 2 views degenerate); zero weight excluded; interpolated mids not measured, unavailable projection null residual/count/weight, invalid observed projection error. No video decoding/tracking or anatomy.

## Fit segment directions without forcing source proportions

Metric directions between mapped landmarks; fitPosition:false avoids absolute source length:
```json
"landmarks":{"chest":{"bone":"chest"},"neck":{"bone":"neck","fitPosition":false},"head":{"bone":"head","fitPosition":false}},
"directions":{"neck_axis":{"from":"chest","to":"neck"},"head_axis":{"from":"neck","to":"head","weight":1}}
```
Include sampled positions. No scale/correspondence/rig change; ordinary positions default. Residual m=unit-vector chord×targetRestLeverM; min endpoint confidence×`weight` default 1 (.001–100). Single axis no twist; noncollinear/off-pivot same bone constrains facing. Direction-only no root position, prior ambiguity.
≤32 metric directions incl capture, periodic/grounded okay, no image. Missing/null/0/coincident source unmeasured, zero target refused. directionConstraints observed-only angles°, lever/weights, length/rest-span, adjacent observed m/s and °/s median/peak interval/no gap bridging. Articulated span mismatch not alone infeasible; excluded positions evidence not zero/outliers.

## Explicit planted contacts (metric grounded clips)

Direct-rest ground:true, named plant/release on resolved supports; anchor key **plant op id**, not part/release. 
```json
"contactAnchors":{"left_down":{"positionM":[0.12,0.03,0.24],"heelM":[0.12,0.03,0.20],"toeM":[0.12,0.03,0.28],"weight":100}}
```
positionM sole recipeWorld metres; floor Y=-groundShift×metersPerUnit. Optional explicit tiny clearance (10–100µm) within bound, not automatic offset/tolerance. heelM+toeM optional pair on/above floor (round markers may rise), sole ≠ flatness/no slip. One anchor/plant until release/end. Optional one-shot rootTranslation true (0 locked), loop false retains path. `weight` default 100 (1–1000000) squared metre residual no Huber. No image+metric anchor mix; contacts-only landmarks:{},samples:[].
Axial heel/toe patches, only plant/release, match geometry. Refuse unresolved/mismatched socket overrides/dynamics/stretch pulls/spineless plants/partial ground. Solve observations/boundaries/baked planted keys ≤128/work; anchor-only keys borrow neighbor corrections incl wrap. Within quarter frame share observed key; distinct/exact bounds retained.
contactConstraints height/lateral anchor error/drift before/after keys/mids/bounds; height1% leg length, lateral5% incl anchor errors. Candidate needs selected limits/original contact tests; optional anchors fail anchorsMet:false/candidateSatisfiesContactIntent:false. Invalid plant measured internally without check-only ops; original ops retained and errors. No hold past release, sole plane/roll/whole-skin guarantee.

### A planted support across a periodic seam

1s loop release .2, plant .7→.7–1.2s; alternate or whole lap plant. Anchor recipeWorld first-lap plant (.7), not phase zero/root-relative; start previous anchor minus baked lap translation, end supplied. Shared local world endpoint solve. Root yaw retained, height/physical orientation closes (unwrapped whole turns okay); explicit rootMotion travel else lap0; nonzero displacement impossible whole-lap fixed plant. Original checks retained; wrap/worst unwrapped seconds, second-lap markers add measured lap (not doubled root). Boundary landmarks/contacts/local quaternion closure/adjacent-key secant/retained journey separate. No inferred gait or periodic root fit.

## Import BVH observations

```sh
globberator motion bvh-inspect performance.bvh
globberator motion bvh-observations performance.bvh --map map.json --out observations.json
globberator motion fit RECIPE --observations observations.json --out fitted
```
Inspection numeric nodes incl End Sites, names/parents/rest offsets **unknown source units**, channel order, frames/time, span=(frames−1)×step. BVH declares neither units nor axes; source convention required. Labels ≤1024 bytes.

```json
{"source":{"metersPerUnit":0.01,"up":"+Y","forward":"+Z","handedness":"right","frame":"world","targetOriginM":[0,0,0]},
 "positionChannels":"relative","clip":"gesture","length":1,
 "rotations":["shoulder","elbow"],"rootTranslation":true,
 "landmarks":{"wrist":{"joint":7,"bone":"wrist"},"tip":{"joint":8,"bone":"wrist","offsetM":[0.03,0,0]}},
 "frames":[0,60],"every":2}
```
Orthogonal signed axes (+X,-X,+Y,-Y,+Z,-Z); right/left handedness incl rotation sign. Ordered intrinsic Euler/translation incl non-root, convert to right-handed +Y up/+Z forward metres. positionChannels:"relative" offsets from rest; "absolute" includes joint OFFSET ([Blender 4.5 exporter](https://github.com/blender/blender/blob/v4.5.0/scripts/addons_core/io_anim_bvh/export_bvh.py)); subtract matching OFFSET component before each ordered channel, preserve untranslated axes. Convention required if translated joint OFFSET nonzero, else equivalent. Inspection first-frame values and channel-minus-offset evidence, not proof. Numeric joint/End Site IDs incl duplicates; offsetM target bind, no source rotation copying.
world retains absolute translation/travel; targetOriginM additive m default0 before floor lift. rootRelative removes source root translation **not its rotation**, then offset; rootTranslation:false; no inferred rest height/scale/initial pose.
frames inclusive zero-based [start,end] default all ≥2; every default1 selects stride incl end (no interpolation). ≤128 samples/32 landmarks; finite mapped point/target offset ±10000m components. Target starts0, length must match sample span (1% raw step or justified accumulated printed rounding ≤10% step); snap final only and report original times/adjustment. Otherwise retime:true scales all times. iterations/huberM pass through. Read-only input, new ordinary 3D obs JSON; report frames/root displacement. Shared fit scopes, no automatic yaw/contact/correspondence.

## Import C3D markers

```sh
globberator motion c3d-inspect markers.c3d
globberator motion c3d-observations markers.c3d --map map.json --out observations.json
```
Then fit as [BVH](#import-bvh-observations). Intel/IEEE little-endian C3D, positive scale signed int16 coordinates; negative already-scaled float32. Validates header/typed point params/interleaved analog stride. No analog/force plate/event/vendor long-frame, DEC/VAX, SGI/MIPS or ambiguous segmented labels. Nonposition groups (angles/forces/moments/powers/scalars/unknown label type) unsupported; mixed positional markers usable; type groups lacking label params refused. No runtime dependency; ≤64MiB.
Inspection POINT:LABELS, POINT:UNITS, rate/span/storage/per-marker valid/missing/residual ranges. Header original range provenance only. Stored count from POINT:FRAMES int/integral float, clock POINT:RATE incl fractional. Stored samples 1..N; map zero-based stored indices **not raw video frame numbers**.

```json
{"source":{"metersPerUnit":0.001,"up":"+Z","forward":"+Y","handedness":"right","frame":"world","targetOriginM":[0,0,0]},
 "clip":"gesture","length":1,"rotations":["shoulder","elbow"],"rootTranslation":true,
 "landmarks":{"wrist":{"marker":7,"bone":"wrist"},"outer":{"marker":8,"bone":"wrist","offsetM":[0.03,0,0]}},
 "frames":[0,60],"every":2}
```
Marker IDs incl duplicate labels; signed axes/handedness explicit. Recognized POINT:UNITS must match conversion; unknown reported, explicit conversion. targetOriginM additive before lift. Only frame:"world" (no source root), rootTranslation target control only. No inferred correspondence. [BVH](#import-bvh-observations) frame selection/stride/retime/length/bounds. Report stored times/header range, no mapping to raw video frames; no interpolation/gap-fill.
Invalid packed residual word = null; valid packed word + IEEE NaN missing, counts separately; infinity with valid word refused. Zero residual finite valid. Confidence1, not residual/camera-mask probability. Residual low unsigned byte × abs(POINT:SCALE), full signed packed word missingness. Report selected coverage/residual range source units/metres. Read-only input.
[Format](https://www.c3d.org/HTML/Documents/theparametersection.htm), [header](https://www.c3d.org/HTML/Documents/theheadersection.htm), [int points](https://www.c3d.org/HTML/Documents/notesforprogrammersinteger3ddata.htm), [float points](https://www.c3d.org/HTML/Documents/notesforprogrammersfloatingpoint3ddata1.htm), [POINT:FRAMES](https://www.c3d.org/HTML/Documents/pointframes1.htm).

## Import animated GLB pivots

```sh
globberator motion glb-capture-inspect source.glb
globberator motion glb-observations source.glb --map map.json --out observations.json
```
Then fit as [BVH](#import-bvh-observations). Existing animation/world evaluator, no renderable scene. Inspection original zero-based node IDs, optional duplicate/absent names, parent/skin membership, indexed clips, actual sampler key span (not FPS/accessor min/max); unsupported reasons, selected conversion independently validates.

```json
{"source":{"metersPerUnit":1,"up":"+Y","forward":"+Z","handedness":"right","frame":"world","targetOriginM":[0,0,0]},
 "animation":0,"clip":"gesture","length":1,"rotations":["shoulder","elbow"],"rootTranslation":true,
 "landmarks":{"tip":{"node":7,"bone":"wrist"},"center":{"node":8,"bone":"chest"}},
 "sourceInterval":[2,3],"sourceTimes":[2,2.25,2.5,3]}
```
Index identity animation/node. GLB world **metres**, metersPerUnit:1; no design-scale multiplication. [Explicit alignment](#import-bvh-observations), `frame:"world"` only (keep ancestors/root), no inferred root/anatomy/correspondence. Node world pivot not skinned vertex; offsetM target bind.
Default union actual channel times incl earliest/latest even first nonzero; `sourceInterval` trims within bounds including endpoints; `every` selects stride including end OR increasing absolute `sourceTimes` including both bounds (intermediate samples allowed). ≤128 samples/32 landmarks; excessive union needs explicit selection, never silent downsample. Target starts0 preserves span unless retime:true scales to length. Clock mismatch snap final only ≤10% smallest relevant raw/sample interval, report actual times/adjustment, interval/animation/node IDs. No hidden looping/zero prefix.
Embedded glTF2 GLB; finite static TRS/affine matrix, acyclic single-parent nodes, dense contiguous FLOAT LINEAR/STEP/CUBICSPLINE finite nonnegative strictly increasing input/valid output shapes. Static matrix parents/animated scales allowed. Refuse animated matrix nodes, sparse/strided animation, external buffers, compression/unsupported transform-animation extensions. Bounds 64MiB file, JSON/nodes/depth/key-value/sampling work. Geometry/textures not decoded. Morph weights validated counts/values but ignored for pivots, not surface capture. Zero/nonfinite evaluated cubic rotation at requested sample refused, not identity (not continuous validation). [Shared fit limits](#shared-fitting-behavior).
[glTF2 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html). [Reference overlay](rig-fit.md#review-on-the-reference-image) saved calibrated points on PNG at recorded camera/time, no refit/depth/skin validation.
