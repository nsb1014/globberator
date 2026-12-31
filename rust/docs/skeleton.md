# Author joint trees

`skeleton.joints`: custom trees beside generated bones. `globberator rig resolve RECIPE` gives names/axes; [constraints](#constraints) for moving joints.

## Joint fields

| Field | Meaning | Default |
| --- | --- | --- |
| `id` | Stable, unique name. Topology edits and references use it | required |
| `parent` | Another authored joint or any generated bone, such as `bend` or `fore_upper_L` | `root` |
| `at` | Rest translation in the parent's frame, recipe units | `[0, 0, 0]` |
| `rotate` | Local orientation, degrees about the parent's x, then y, then z | `[0, 0, 0]` |
| `station` | Bind the joint to a trunk station (see below) | none |
| `name` | Export name, if it differs from `id` | `id` |
| `mirror` | Make a left (`_L`) and right (`_R`) copy of this joint's subtree | `false` |
| `repeat` | `{"count": N, "at": [...], "rotate": [...]}`: N copies, each stepped by `at` and `rotate` | none |
| `constraint` | A limit, see [constraints](#constraints) | zero allowed motion when undeclared |
| `radius` | Clay radius at the joint: a rounded cone to each child, or a ball at a leaf. Without it the joint is a bone only | none |
| `contacts` | Named points in the joint's frame, reported as `NAME.key` | none |
| `blend` | Smooth blend radius of the joint's clay | 0.02 |
| `socket`, `role` | Labels kept with the placed joint | none |
| `facing` | The direction a `socket` faces, in the joint's own axes. A right copy mirrors its x | `[0, 0, 1]` |

Joint frame X sideways/Y up/Z forward; list order arbitrary.

| Coordinate context | Frame |
| --- | --- |
| Recipe world | +X creature left, +Y up, +Z forward |
| Authored joint placement `at`, `rotate` | Parent (or station) frame; rotation X then Y then Z |
| Authored joint constraint | Placed local frame |
| Exact-name `rig.constraints`, groups | Recipe-world rest frame |
| Generated limb articulation | Authored mount/segment frame |
| Direct animation rotations and translations | Local Z then X then Y degrees; translations in parent axes |

Use the resolved axes in [rig inspect](rig-inspect.md), not an assumed anatomical Euler axis.

`prims.params.joints`: ≥2 exact bone names root first; shapes relative to first joint, weighted along chain. Omit `mount,on,onLimb,mirror`.

### Mark a foot

Support: authored branch ≥2 joints, terminal `contacts.heel` and `contacts.toe` on actual sole in local frame; optional `contacts.sole` lowest point.

```json
{"contacts":{"heel":[0,-0.03,-0.04],"sole":[0,-0.03,0],"toe":[0,-0.03,0.05]}}
```

Exact terminal name for `plant`/`release` in [grounded clip](motion-controls.md#say-when-a-clip-is-on-the-ground). `prims.params.joints` follows chain; plain `params.chain`/ordinary sockets do not mark feet. [Motion audit](motion-audit.md).

### Station and parent

`station`: `at`/`rotate` relative to station center/axes; joint follows station, `parent` controls hierarchy only.

```json
{"skeleton": {"joints": [
  {"id": "fin", "parent": "bend", "station": "mid", "at": [0.14, -0.04, 0], "rotate": [0, 0, -20], "mirror": true, "radius": 0.03},
  {"id": "fin_mid", "parent": "fin", "at": [0.12, 0, 0], "radius": 0.022},
  {"id": "fin_a", "parent": "fin_mid", "at": [0.1, 0, 0.05], "radius": 0.012},
  {"id": "fin_b", "parent": "fin_mid", "at": [0.1, 0, -0.06], "radius": 0.012}
]}}
```

Mirrored fin on `bend`, station `mid`; shifting `mid` moves both fins/four tips equally.

### Mirrors

Mirror across host's local middle (not world on bent trunk); mirrored limits give symmetrical angles.

Scene extras `globberator.jointMotionContract`: frozen frames/limits, not live glTF constraints. `rig inspect`/`rig reach` resolve recipe axes/limits; [check --glb](check-glb.md) verifies actual motion against contract.

## Constraints

Undeclared joints: zero rotation/translation, unit scale (editable default, not fixed type). Geometry/static needs no declaration. Out-of-range animation errors name joint/source, no silent freeze/widen.

Flat object: `skeleton.joints[].constraint` placed local axes or `rig.constraints["exactBoneName"]` recipe-world rest axes. No duplicate limb articulation.

| `type` | Fields | Meaning |
| --- | --- | --- |
| `fixed` | none | Deliberately no rotation, distinct from undeclared |
| `hinge` | `axis`, `min`, `max`, optional `reference` | Signed right-handed degrees about a declared axis; bind sits at the reference angle (default 0) |
| `swing` | `axis`, `up`, `cone`, `twist: [min, max]` | Swing cone and signed twist bounds, with a non-collinear reference up direction |
| `free` | `forward`, `up` | Unrestricted rotation with a stable non-collinear reference frame |

`translation:[[xmin,xmax],[ymin,ymax],[zmin,zmax]]`: recipe-unit bind displacement, declaration frame. `scale`: same intervals, positive factors in emitted local bind axes. Either without rotation type. Scene travel `rootMotion`; native slides/glides authorize own coordinates only. Explicit nonzero intervals needn't include bind; omitted animated channels at bind still checked.

[Articulation](rig-controls.md#articulation) for generated mirrored chains. `rig resolve RECIPE`: assembled `jointIntents`, resolved frames/sources. Missing axes/frame ≠ free.

Shared exact joint range in recipe-world rest axes:

```json
{"rig":{"constraintGroups":[
  {"joints":["neck_0","neck_1","neck_2"],
   "constraint":{"type":"hinge","axis":[1,0,0],"min":-20,"max":30}}
]}}
```

Exact names only: no wildcard/descendant inference/anatomical axis/default range. Listed joints share declaration incl. translation/scale, unlisted unchanged. Duplicate names, unknown joints or competing same-channel declarations error even if equal. Separate channels can be independent; different ranges separately. Reports name actual joint/group path.


A tree cannot hold a closed loop such as a four-bar jaw. See
[linked joints](links.md).

## Edit the tree

Use [topology edits](topology-edits.md#edit-the-tree) to insert, branch,
split, reparent, detach, mirror or remove joints, previewing the affected
references before writing a new candidate.

## Pose and solve limits

`globberator rig reach RECIPE --spec REACH.json`: pose signed hinges or solve targets within limits.

```json
{
  "angles": {"arm_tip_L": "max", "fore_knee_L": 30},
  "solves": [
    {"chain": ["fore_upper_L", "fore_lower_L", "fore_foot_L"], "target": [0.3, 0.05, 0.4], "pole": [0.3, 0.4, 0.6]},
    {"from": "tail_0", "to": "tail_4", "target": "head", "solver": "iterative", "iterations": 300}
  ]
}
```

- `angles`: hinge degrees in its convention (rest `reference`) or `min`/`max`; out-of-range clamped/reported.
- `chain` or `from`/`to`, point/bone `target`, optional `pole`. `solver`: `auto` default (closed form two segments, bounded damped least squares otherwise), `twoLink`, `iterative`. `tolerance`: 1e-5 recipe units, `iterations`: 200.
- Target dependencies ordered; no shared driven joint.

Solve: angles, `activeLimits`, `residual`; nearest legal pose if short. `reachable`:

| `reachable` | Do |
| --- | --- |
| `true` | Nothing. With `proof: "withinRange"` the solve stopped short, but turning the root would get there |
| `false` | Move the target or the root. `beyondReach` is too far, `insideFold` is closer than the joints can fold |
| `null` | Not known. Raise `iterations`, or look at the active limits |

`reachRange` is the nearest and farthest the end can be from the root.

Result `tracks`: `bone:NAME.rotation` keys for [direct bone controls](motion-controls.md).

## Inspect

`globberator rig inspect RECIPE --out DIR` draws `limits.png`: each joint's axes (orange x, teal
y, dark z), an arc for each hinge and a cone for each swing. `rig.json` lists the limits.

## Bent trunks and paired items

On a bent or rolled trunk, pairs mirror across the trunk's own middle where they are
mounted. With a straight trunk, or `frame: "world"` in the mount, they mirror across the
world's.

## Hang shapes from the tree

`socket` label targets `attach --socket`/`swapTip`. [Volumes/membranes/anchors](volumes-and-membranes.md): joints, stations, sockets, surfaces (branch profile, girdle, web).
