# Author joint trees

`skeleton.joints` adds trees beside generated bones. `globberator rig resolve RECIPE` reports names and axes. See [constraints](#constraints) for motion.

## Joint fields

| Field | Meaning/default |
|---|---|
| id | Required stable unique reference |
| parent | Authored/generated bone (e.g. bend/fore_upper_L), root default |
| at,rotate | Parent-frame translation recipe units/XYZ degrees; each [0,0,0] |
| station | Bind trunk station, default none |
| name | Export name, defaults id |
| mirror | Copies subtree _L/_R, false |
| repeat | {"count":N,"at":[...],"rotate":[...]} N stepped copies, none |
| constraint | [Limit](#constraints), undeclared zero |
| radius | Cone to each child/ball leaf; none bone only |
| contacts | Joint-frame named points, NAME.key; none |
| blend | Clay smooth radius .02 |
| socket,role | Placed labels, none |
| facing | Socket direction own axes, right mirrors X; [0,0,1] |

Joint order is arbitrary. Frame X is sideways, Y up, Z forward; world +X is creature left. `at` and `rotate` use parent or station axes, with rotation X then Y then Z. Authored constraints use placed local axes. Exact-name `rig.constraints` and groups use recipe-world rest axes. Generated articulation uses mount or segment axes. Direct animation rotates locally in degrees, Z then X then Y, and translates in parent axes. [Rig inspect](rig-inspect.md) shows actual axes rather than assumed Euler axes.
`prims.params.joints` requires at least two exact bone names, root first. Shapes are relative to the first joint and weights follow the chain. Omit `mount`, `on`, `onLimb` and `mirror`.

### Mark a foot

Author a branch of at least two joints. Mark actual sole contacts in the terminal joint's local frame:
```json
{"contacts":{"heel":[0,-0.03,-0.04],"sole":[0,-0.03,0],"toe":[0,-0.03,0.05]}}
```
`heel` and `toe` are required; optional `sole` is the lowest point. Use the exact terminal name for `plant` and `release` in a [grounded clip](motion-controls.md#say-when-a-clip-is-on-the-ground). `prims.params.joints` follows the chain. Plain `params.chain` and ordinary sockets do not mark feet. See [audit](motion-audit.md).

### Station and parent

With `station`, `at` and `rotate` use the station center and axes. The joint follows the station; `parent` controls hierarchy only:
```json
{"skeleton":{"joints":[{"id":"fin","parent":"bend","station":"mid","at":[0.14,-0.04,0],"rotate":[0,0,-20],"mirror":true,"radius":0.03},{"id":"fin_mid","parent":"fin","at":[0.12,0,0],"radius":0.022},{"id":"fin_a","parent":"fin_mid","at":[0.1,0,0.05],"radius":0.012},{"id":"fin_b","parent":"fin_mid","at":[0.1,0,-0.06],"radius":0.012}]}}
```
Moving mid moves both mirrored subtrees.

### Mirrors

Mirrors use the host's local middle and give symmetrical limit angles. Scene extras `globberator.jointMotionContract` freeze frames and ranges, not live glTF constraints. `rig inspect` and `rig reach` resolve intent; [check --glb](check-glb.md) verifies exported motion.

## Constraints

Undeclared joints allow zero rotation and translation and unit scale, but remain editable (not fixed). Static joints need no declaration. Out-of-range errors name the joint and source without silently freezing or widening. Declare a flat `skeleton.joints[].constraint` in local axes or `rig.constraints["exactBoneName"]` in world rest axes. Do not duplicate limb articulation.

| type | Fields/meaning |
|---|---|
| fixed | None, deliberate zero |
| hinge | axis,min,max,reference optional default 0: bind at reference, signed right-handed ° |
| swing | axis,up,cone,twist:[min,max]: cone + signed twist, noncollinear up |
| free | forward,up noncollinear frame, unrestricted rotation |

`translation:[[xmin,xmax],[ymin,ymax],[zmin,zmax]]` gives bind displacement in recipe units, in the declaration's axes. `scale` uses the same intervals of positive factors in emitted bind-local axes. Either can be declared without a rotation type. `rootMotion` controls scene travel; slide and glide authorize only their own coordinates. Nonzero intervals need not include bind, but omitted animated channels at bind are checked. See [generated articulation](rig-controls.md#articulation). `rig resolve RECIPE` reports assembled `jointIntents` frames and sources. Missing axes or frame do not mean free rotation.
```json
{"rig":{"constraintGroups":[{"joints":["neck_0","neck_1","neck_2"],"constraint":{"type":"hinge","axis":[1,0,0],"min":-20,"max":30}}]}}
```
Groups share a world-rest declaration including translation and scale. Use exact names only; no wildcard, descendant, anatomical or default inference. Unlisted joints stay unchanged. Duplicate names, unknown joints or competing same-channel declarations are errors even when equal. Independent channels and ranges can be declared separately. Reports name the actual joint or group path. Closed loops use [links](links.md), not trees.

## Edit the tree

[Topology edits](topology-edits.md#edit-the-tree): insert, branch, split, reparent, detach, mirror or remove joints. Preview references before writing a candidate.

## Pose and solve limits

`globberator rig reach RECIPE --spec REACH.json`
```json
{"angles":{"arm_tip_L":"max","fore_knee_L":30},"solves":[{"chain":["fore_upper_L","fore_lower_L","fore_foot_L"],"target":[0.3,0.05,0.4],"pole":[0.3,0.4,0.6]},{"from":"tail_0","to":"tail_4","target":"head","solver":"iterative","iterations":300}]}
```
`angles` accepts hinge degrees in the rest-reference convention or `min`/`max`; values are clamped and reported. Specify `chain` or `from`/`to`, a point or bone `target`, and optional `pole`. `solver` accepts `auto` (default: closed form for two segments, otherwise bounded damped least squares), `twoLink` or `iterative`. `tolerance` defaults to 1e-5 recipe units, `iterations` to 200. Dependencies are ordered; no shared driven joint.
Results report `angles`, `activeLimits` and `residual`, using the nearest legal pose if the target is short. `reachable:true` means reachable (`proof:"withinRange"` may still need a root turn). False means `beyondReach` or `insideFold`; move the target or root. Null is unknown; consider iterations and active limits. `reachRange` gives nearest and farthest distance from root. `tracks` supplies `bone:NAME.rotation` keys for [direct controls](motion-controls.md).

## Inspect

`globberator rig inspect RECIPE --out DIR` draws `limits.png` with orange X, teal Y and dark Z axes, hinge arcs and swing cones. `rig.json` lists limits.

## Bent trunks and paired items

Bent or rolled trunks mirror across the local middle at the mount. Straight trunks or mount `frame:"world"` mirror across world axes.

## Hang shapes from the tree

A `socket` label targets `attach --socket` and `swapTip`. [Volumes, membranes and anchors](volumes-and-membranes.md) use joints, stations, sockets or surfaces to define branch profiles, girdles and webs.
