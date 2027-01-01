# Author joint trees

Declare custom joint trees in `skeleton.joints` beside generated bones.
For actual names and legal axes use `globberator rig resolve RECIPE`; declare
[constraints](#constraints) for each intended moving joint.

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

In a joint's frame x is sideways, y up and z forward. The order of the list doesn't matter.

| Coordinate context | Frame |
| --- | --- |
| Recipe world | +X creature left, +Y up, +Z forward |
| Authored joint placement `at`, `rotate` | Parent (or station) frame; rotation X then Y then Z |
| Authored joint constraint | Placed local frame |
| Exact-name `rig.constraints`, groups | Recipe-world rest frame |
| Generated limb articulation | Authored mount/segment frame |
| Direct animation rotations and translations | Local Z then X then Y degrees; translations in parent axes |

Use the resolved axes in [rig inspect](rig-inspect.md), not an assumed anatomical Euler axis.

A `prims` part can follow a chain of joints with `params.joints`, a list of
two or more exact bone names, root first. Its shapes are weighted along that
chain and authored relative to the first joint. The joints place the part, so leave out
`mount`, `on`, `onLimb` and `mirror`.

### Mark a foot

An authored branch of at least two `skeleton.joints` ending in a joint with
both `contacts.heel` and `contacts.toe` is a support. Place these points on the
actual sole in that joint's local frame; an optional `contacts.sole` marks its
lowest point. For example, on the terminal joint:

```json
{"contacts":{"heel":[0,-0.03,-0.04],"sole":[0,-0.03,0],"toe":[0,-0.03,0.05]}}
```

Use the support's exact terminal joint name for `plant` and `release` in a
[grounded clip](motion-controls.md#say-when-a-clip-is-on-the-ground). A `prims`
part using `params.joints` can follow this chain. Plain `params.chain` parts and
ordinary sockets do not by themselves establish foot support. A joint with
contacts but without a supported heel-to-toe branch is reported as
`authoredContacts` with `support:false` in `motion plan`.

GLB markers use `socket_KEY` for the sole, `contact_KEY_heel` and
`contact_KEY_toe`. Additional authored patch points (alphanumeric contact
names) export as `contact_KEY_NAME`; these give the patch width for observing
roll about the heel-toe line and are audited as `markerDrift`, not solved
automatically. See [motion audit](motion-audit.md).

### Station and parent

With a `station`, `at` and `rotate` start from that station's centre and axes, and the
joint moves with the station. `parent` then only says which bone it hangs from.

```json
{"skeleton": {"joints": [
  {"id": "fin", "parent": "bend", "station": "mid", "at": [0.14, -0.04, 0], "rotate": [0, 0, -20], "mirror": true, "radius": 0.03},
  {"id": "fin_mid", "parent": "fin", "at": [0.12, 0, 0], "radius": 0.022},
  {"id": "fin_a", "parent": "fin_mid", "at": [0.1, 0, 0.05], "radius": 0.012},
  {"id": "fin_b", "parent": "fin_mid", "at": [0.1, 0, -0.06], "radius": 0.012}
]}}
```

This fin branches from the trunk bone `bend`, is placed on station `mid` and
splits into two tips. Moving `mid` sideways moves both fins and all four tips
by the station's displacement.

### Mirrors

A mirrored joint is copied across the middle of whatever it hangs from, which on a bent
trunk isn't the world's. Its limits are mirrored too, so the same angle poses both sides
alike.

The exported file includes a frozen resolved joint motion contract in its scene
extras (`globberator.jointMotionContract`), including the resolved frames and
limits. These are not live glTF constraints. `rig inspect` and `rig reach` show
the recipe's resolved axes and limits; [check --glb](check-glb.md) measures
the file's actual motion against its frozen contract.

## Constraints

Every actual joint starts with zero allowed rotational and translational
motion and a scale factor of 1. This is an editable default range, not
a permanent fixed joint type. Geometry-only builds need no declarations.
Declare the intended motion of joints that will move; static joints can
remain undeclared. An animation outside its declared range names the joint
and its source instead of silently freezing or widening it.

Use the same flat constraint object under an authored
`skeleton.joints[].constraint`, or `rig.constraints["exactBoneName"]`
for a generated or exact named joint. Skeleton-joint directions are in its
placed local frame; exact-name directions are in recipe-world rest axes.
Do not also declare the same joint through a limb's articulation.

| `type` | Fields | Meaning |
| --- | --- | --- |
| `fixed` | none | Deliberately no rotation, distinct from undeclared |
| `hinge` | `axis`, `min`, `max`, optional `reference` | Signed right-handed degrees about a declared axis; bind sits at the reference angle (default 0) |
| `swing` | `axis`, `up`, `cone`, `twist: [min, max]` | Swing cone and signed twist bounds, with a non-collinear reference up direction |
| `free` | `forward`, `up` | Unrestricted rotation with a stable non-collinear reference frame |

Optional `translation: [[xmin,xmax],[ymin,ymax],[zmin,zmax]]` gives
allowed displacement from bind in the declaration frame, in recipe units.
Optional `scale` uses the same interval format for positive factors in the
emitted local bind axes. Either may be declared without a rotation type.
Separate scene journeys use `rootMotion`. Native part slides and surface
glides authorize their own coordinates, not arbitrary joint motion. Explicit
nonzero pose intervals need not contain the geometry bind pose, but omitted
channels in an animation are still at bind and are checked.

Use [articulation](rig-controls.md#articulation) to declare a generated
limb's chain and mirror compactly. `globberator rig resolve RECIPE` reports
the actual assembled `jointIntents` with their resolved frames and sources.
A missing axis or reference frame does not imply a free joint.

For several exact resolved joints that intentionally use the same range in
recipe-world rest axes, write it once:

```json
{"rig":{"constraintGroups":[
  {"joints":["neck_0","neck_1","neck_2"],
   "constraint":{"type":"hinge","axis":[1,0,0],"min":-20,"max":30}}
]}}
```

Use names from `rig resolve`; no wildcard, inferred descendants, shared
anatomical axis, or default range is supplied. Each listed joint receives
the same exact-name declaration, including any explicit translation/scale.
An unlisted joint is unchanged. Duplicate names in one group, unknown
joints, and competing declarations of the same rotation, translation or
scale are errors (even if the values match). Separate channels may be
declared independently; for a different range, leave that joint out of the
group and declare it separately. Reports name each actual joint and the
group constraint path.


A tree cannot hold a closed loop such as a four-bar jaw. See
[linked joints](links.md).

## Edit the tree

Use [topology edits](topology-edits.md#edit-the-tree) to insert, branch,
split, reparent, detach, mirror or remove joints, previewing the affected
references before writing a new candidate.

## Pose and solve limits

`globberator rig reach RECIPE --spec REACH.json` poses hinge joints at angles or
at their limits, and solves reach targets inside every limit.

```json
{
  "angles": {"arm_tip_L": "max", "fore_knee_L": 30},
  "solves": [
    {"chain": ["fore_upper_L", "fore_lower_L", "fore_foot_L"], "target": [0.3, 0.05, 0.4], "pole": [0.3, 0.4, 0.6]},
    {"from": "tail_0", "to": "tail_4", "target": "head", "solver": "iterative", "iterations": 300}
  ]
}
```

- `angles` maps a hinge joint to degrees in its own convention (rest is
  `reference`), or to `min` or `max`. A value outside the limit is clamped
  and reported.
- A solve names its chain with `chain` or `from` and `to`, a `target` point
  or bone, and an optional `pole`. `solver` is `auto` (the default),
  `twoLink` or `iterative`. `auto` uses the closed form on a two-segment
  chain and bounded damped least squares otherwise. `tolerance` defaults to
  1e-5 recipe units and `iterations` to 200.
- A solve whose target another one moves runs after it. Two solves can't drive one joint.

Each solve gives the joint angles, the limits it met (`activeLimits`) and how far it
missed (`residual`). A solve that falls short still gives the nearest pose inside the
limits. `reachable` says whether the target can be reached at all:

| `reachable` | Do |
| --- | --- |
| `true` | Nothing. With `proof: "withinRange"` the solve stopped short, but turning the root would get there |
| `false` | Move the target or the root. `beyondReach` is too far, `insideFold` is closer than the joints can fold |
| `null` | Not known. Raise `iterations`, or look at the active limits |

`reachRange` is the nearest and farthest the end can be from the root.

The result's `tracks` are `bone:NAME.rotation` keys for
[direct bone controls](motion-controls.md), so a solved pose can be keyed
into a clip.

## Inspect

`globberator rig inspect RECIPE --out DIR` draws `limits.png`: each joint's axes (orange x, teal
y, dark z), an arc for each hinge and a cone for each swing. `rig.json` lists the limits.

## Bent trunks and paired items

On a bent or rolled trunk, pairs mirror across the trunk's own middle where they are
mounted. With a straight trunk, or `frame: "world"` in the mount, they mirror across the
world's.

## Hang shapes from the tree

A joint's `socket` label makes it a target for `attach --socket` and
`swapTip`. Volumes and membranes hang from joints, stations, sockets or
surfaces through anchors: for example, a sampled profile along a branch, a
girdle at its root or a web between two tips. See
[volumes, membranes and anchors](volumes-and-membranes.md).
