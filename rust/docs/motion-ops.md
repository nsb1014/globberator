# Typed motion ops

Clip ops list with length seconds/direct rest or supportSchedule phase 0–1. Angles degrees, rest recipe coordinates X lateral/Y up/Z forward. [Tracks](motion-controls.md).

## Common keys

id default opN (conflicts/dependencies/events); start/end active, ramp fade both ends, ease smooth(default)/linear; weight 0–1; blend exclusive(default)/add/override, priority winning override; after op IDs must end first, no cycle. Exclusive/add compose underlying rotation; override replaces rest-relative over envelope. Overlap incl raw rotation requires add or strictly higher-priority override.

## Axes and chains

chain limb key or UID (both), spine/tail, bone:NAME. axis x/y/z/pitch/yaw/roll/vector or bend/side/twist resolved per bone; UID mirrors world axes right.

## Op kinds

| Op | Keys | Effect |
|---|---|---|
| oscillate | chain axis amp bias cycles\|period phase | sinusoid; loop whole cycles else motion.loopSeam |
| wave | + wavelength growth | wavelength chain lengths, tip amplitude scaling |
| twist | chain angle distribution | roll along length, even/root/tip; endpoints not preserved |
| reach | limb target iterations | hinge CCD, rest target; residual clamp |
| track | bone target aim maxDeg | aim point, beyond max clamp/reported |
| grip/compress/extend | limb amount unlimitedDeg | far bend limit/larger-magnitude limit/straight; unbounded use unlimitedDeg and report |
| follow | chain source bone delay gain | delayed damped op down chain |
| swing | limb lift | bend lift; op footup/down, finished stance gives clip events |
| plant/release | limb | alternating checks, [below](#typed-contacts) |
| balance | swings amount chain | lean spine away from lifted side in named swings |
| lock | chain | no writes, chain+ancestors free of secondary |
| along | chain path or keys, repeat cycles | [curve](#follow-a-curve) |
| hold | limb or bone, to at point turn | [grip/facing](holds.md) |
| settle | on press tilt | lower body to [pads](pads.md) |

## Follow a curve

`{"op":"along","chain":"trunk","blend":"override","keys":[[0,[[0,0,0],[0,-0.35,0.28],[0,-0.95,0.28]]],[1,[[0,0,0],[0,0.2,0.42],[0,0.42,0.3],[0,0.3,0.12]]]]}`

chain ≥2 sequential bones (spine/limb/list). path [x,y,z] recipe units OR keys [time,points] differing counts; joints ease between bends. repeat:true repeats path as needed; cycles times root→tip over op, negative reverse, integer closes loop. Translates to first joint, keeps direction, follows body; override replaces bends, else adds. Pair UID mirrors right, explicit _R exact drawn path. Fixed lengths; short path extends straight (pastPathEnd), tight bends cut across (farthestFromPath). Limits reported only (clamps past bendLimits/constraint, limitsChecked coverage); too-short repeat refused with required repeats. ops.paths (try --clip curves) sharpest bend/location/time of op before blend/holds/springs.

## Typed contacts

plant at until next release or whole cycle; no solve ([holds](holds.md)); build motion.typedContact refusal for lift or drift >5% leg length with time/cause. Footfalls from finished clip.

## Secondary motion and locks

Springs after ops, not written/locked bones/ancestors; secondary.blocked and retained spring amount. [motion touch](touch.md)/[motion clear](clear.md) contacts/repair.
