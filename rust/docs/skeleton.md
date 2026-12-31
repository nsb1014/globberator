# Author joint trees

skeleton.joints beside generated bones; globberator rig resolve RECIPE names/axes; [constraints](#constraints) for motion.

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

Order arbitrary. Frame X side/Y up/Z forward; world +X creature left. at/rotate parent or station axes X→Y→Z; authored constraint placed local; exact-name rig.constraints/groups recipe-world rest; generated articulation mount/segment. Direct animation local Z→X→Y degrees, translation parent axes. Actual axes [rig inspect](rig-inspect.md), not assumed Euler.
prims.params.joints ≥2 exact root-first bones; shapes first-joint-relative, weights chain; omit mount,on,onLimb,mirror.

### Mark a foot

Author branch ≥2 joints; terminal local actual sole contacts:
```json
{"contacts":{"heel":[0,-0.03,-0.04],"sole":[0,-0.03,0],"toe":[0,-0.03,0.05]}}
```
heel/toe required, sole optional lowest. Exact terminal name plant/release [grounded clip](motion-controls.md#say-when-a-clip-is-on-the-ground). prims.params.joints follows chain; plain params.chain/ordinary sockets don't mark feet. [Audit](motion-audit.md).

### Station and parent

station center/axes at/rotate; follows station, parent hierarchy only:
```json
{"skeleton":{"joints":[{"id":"fin","parent":"bend","station":"mid","at":[0.14,-0.04,0],"rotate":[0,0,-20],"mirror":true,"radius":0.03},{"id":"fin_mid","parent":"fin","at":[0.12,0,0],"radius":0.022},{"id":"fin_a","parent":"fin_mid","at":[0.1,0,0.05],"radius":0.012},{"id":"fin_b","parent":"fin_mid","at":[0.1,0,-0.06],"radius":0.012}]}}
```
Moving mid moves both mirrored subtrees.

### Mirrors

Host local middle, mirrored symmetric limit angles. Scene extras globberator.jointMotionContract frozen frames/ranges not live glTF constraints; rig inspect/rig reach resolve, [check --glb](check-glb.md) verifies exported motion.

## Constraints

Undeclared zero rotation/translation/unit scale editable (not fixed); static needs none. Out-of-range errors joint/source, no silent freeze/widen. Flat skeleton.joints[].constraint local axes or rig.constraints["exactBoneName"] world rest; no duplicated limb articulation.

| type | Fields/meaning |
|---|---|
| fixed | None, deliberate zero |
| hinge | axis,min,max,reference optional default 0: bind at reference, signed right-handed ° |
| swing | axis,up,cone,twist:[min,max]: cone + signed twist, noncollinear up |
| free | forward,up noncollinear frame, unrestricted rotation |

translation:[[xmin,xmax],[ymin,ymax],[zmin,zmax]] recipe-unit bind displacement in declaration axes; scale same positive-factor intervals emitted bind local axes. Either without rotation type. rootMotion scene travel; slide/glide only own coordinates. Nonzero intervals needn't include bind; omitted channels at bind checked. [Generated articulation](rig-controls.md#articulation); rig resolve RECIPE assembled jointIntents frames/sources, missing axis/frame ≠ free.
```json
{"rig":{"constraintGroups":[{"joints":["neck_0","neck_1","neck_2"],"constraint":{"type":"hinge","axis":[1,0,0],"min":-20,"max":30}}]}}
```
Shared world rest declaration incl translation/scale, exact names only/no wildcard/descendant/anatomical/default inference; unlisted unchanged. Duplicate/unknown/competing same-channel declarations error even equal; independent channels/ranges separately; reports actual joint/group path. Loops not trees: [links](links.md).

## Edit the tree

[Topology edits](topology-edits.md#edit-the-tree): insert/branch/split/reparent/detach/mirror/remove; preview references before candidate.

## Pose and solve limits

`globberator rig reach RECIPE --spec REACH.json`
```json
{"angles":{"arm_tip_L":"max","fore_knee_L":30},"solves":[{"chain":["fore_upper_L","fore_lower_L","fore_foot_L"],"target":[0.3,0.05,0.4],"pole":[0.3,0.4,0.6]},{"from":"tail_0","to":"tail_4","target":"head","solver":"iterative","iterations":300}]}
```
angles hinge degrees/rest reference or min/max, clamped/reported. chain or from/to, point/bone target, pole optional. solver auto default (2-segment closed form else bounded damped least squares), twoLink/iterative; tolerance 1e-5 recipe units, iterations 200. Dependencies ordered, no shared driven joint.
angles/activeLimits/residual, nearest legal pose if short; reachable true (proof:"withinRange" may need root turn), false (beyondReach/insideFold, move target/root), null unknown (iterations/active limits). reachRange near/far root distance; tracks bone:NAME.rotation [direct controls](motion-controls.md).

## Inspect

globberator rig inspect RECIPE --out DIR: limits.png axes orange x/teal y/dark z, hinge arcs/swing cones; rig.json limits.

## Bent trunks and paired items

Bent/rolled: local middle of mount; straight or mount frame:"world": world mirror.

## Hang shapes from the tree

socket label attach --socket/swapTip; [volumes/membranes/anchors](volumes-and-membranes.md) joint/station/socket/surface, branch profile/girdle/web.
