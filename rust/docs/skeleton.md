# Author joint trees

A version 2 recipe can declare its own joints in `skeleton.joints`, beside
the bones its trunk, limbs and parts generate. Authored joints can branch,
mirror, repeat, bind to a trunk station and carry a limit. Generated rigs
are unchanged: a recipe without `skeleton` builds exactly as before, and a
version 1 recipe does not build the field.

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
| `constraint` | A limit, see [constraints](#constraints) | free |
| `radius` | Clay radius at the joint: a rounded cone to each child, or a ball at a leaf. Without it the joint is a bone only | none |
| `contacts` | Named points in the joint's frame, reported as `NAME.key` | none |
| `blend` | Smooth blend radius of the joint's clay | 0.02 |
| `socket`, `role` | Labels kept with the placed joint | none |
| `facing` | The direction a `socket` faces, in the joint's own axes. A right copy mirrors its x | `[0, 0, 1]` |

A joint's frame has x lateral, y up and z forward, like the trunk frame.
Declaration order does not matter: the tree is built parent first. Every
field is checked: an unknown key, a non-finite vector, a missing parent or
station, a cycle or a duplicate export name fails with a JSON Pointer to the
field (`recipe.unknownField`, `recipe.invalidField`, `rig.unknownParent`,
`rig.unknownStation`, `rig.cycle`, `rig.ambiguous`).

A `prims` part can follow a chain of joints with `params.joints`, a list of
two or more exact bone names, root first. Its shapes are weighted along that
chain and authored relative to the first joint. Such a part takes its place
from the joints, so it may not also carry `mount`, `on`, `onLimb` or
`mirror` (`rig.ambiguousHost`).

### Station and parent

`station` and `parent` do different jobs. With `station`, the joint's origin
is the station's centre and its axes are the station's transported frame
(lateral, up, tangent); `at` and `rotate` are measured in that frame. The
parent then supplies the hierarchy only: which bone the joint hangs from in
the exported skeleton. When the station moves, the joint moves with it once,
not once for the station and again for the parent. The joints below it
follow through their own `at`.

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

A mirrored joint is copied across a plane in its own context, never world X:
between a generated pair (`fore_upper_L` and `fore_upper_R`) when the parent
is one side of a pair, otherwise the parent's (or station's) local midplane
through the joint's origin. The right copy's frame is the reflected left
frame with x flipped, so it stays right-handed. Its limit is mirrored with
it: a hinge keeps its limits about `(x, -y, -z)` and a swing cone points along
`(-x, y, z)` with its twist range negated. The pair then poses as mirror
images at both extremes of an asymmetric limit.

### Binds

The exported binds stay translation-only, like every generated bone: the
joint frame orients children, constraints and contacts, and `rig resolve`
reports it, but the GLB rest rotation is the identity. A runtime that reads
the GLB reproduces the joint positions, parents and clips exactly; it does not
receive the authored frames or limits. `rig inspect` and `rig reach` report
them in recipe space.

## Constraints

| `type` | Fields | Meaning |
| --- | --- | --- |
| `fixed` | none | No rotation |
| `hinge` | `axis`, `min`, `max`, optional `reference` | Rotation about one local axis, right-handed, in degrees. The limits are measured from a reference pose `reference` degrees before rest, so rest sits at `reference`, which must lie within `[min, max]` |
| `swing` | `axis`, `cone`, `twist: [min, max]` | Swing within a cone about the local bone axis and twist about it |

An empty range, an axis of zero length or a reference outside the range fails
with `rig.invalidLimit`.

Generated limbs keep their own `bendLimits`. `rig reach` and `rig inspect`
read both kinds: authored constraints in the joint frame, and limb bend
limits about each knee or elbow's bend axis, relative to its rest bend.

A tree can't hold a closed loop of bones, as a four-bar jaw needs. See
[linked joints](links.md).

## Edit the tree

Topology edits go through [the resolver](topology-edits.md) with a revision,
like `swapTip` and `addPair`. Preview first, then write with the same
revision:

```sh
pf rust rig resolve RECIPE --ops OPS.json --revision SHA
pf rust rig resolve RECIPE --ops OPS.json --revision SHA --out NEXT.json
```

| Op | Fields | Effect |
| --- | --- | --- |
| `insertJoint` | `item`, optional `adopt` | Add one joint; `adopt` lists children to move under it |
| `branch` | `from`, `joints` | Grow a chain from a joint or bone; each item defaults its parent to the previous one |
| `splitJoint` | `joint`, `id`, optional `fraction` (0.5) | Insert `id` part-way along the segment into `joint`. A mirror moves to the new top |
| `reparent` | `joint`, `parent`, optional `keep` | Move a joint and its subtree under another parent |
| `detachJoint` | `joint`, optional `to` (`root`), optional `keep` | Move a joint onto a generated bone |
| `mirrorJoint` | `joint`, optional `value` (true) | Turn the subtree's mirror on or off |
| `removeJoint` | `joint`, optional `subtree` | Remove a joint. Its children move to its parent, or go with it when `subtree` is true |

`keep` is `world` by default: `at` and `rotate` are recomputed from the placed
joint so it and its subtree keep their world rest position and authoring
axes. `keep: "local"` keeps the numbers and moves the subtree with its new
parent.

Every world-preserving edit (all but `mirrorJoint` and `keep: "local"`)
then checks every surviving joint on both sides. A mirrored tree reflects
across its parent's midplane, so moving it to a parent with a different
plane, or moving a joint out of its mirrored tree, cannot keep the right
side where it was. Such an edit fails with `rig.restMoved` and names the
joints that would move or disappear. Choose a parent with the same mirror
plane, or add `"allowMove": true` to accept the move; the preview then lists
the joints under `moved`.

The preview's `reach` lists what an edit touches: descendants, motion
tracks, constraints, weights, deformation declarations, skinned regions and
attachments. Live
references to a removed or renamed joint are rewritten only through an
explicit `remap`. These are `bone:NAME.rotation` tracks and their chains,
`rig.pivots`, `rig.links`, `rig.glides`, skin paint and diffusion regions, the joints a `prims` part
follows, membrane rail and volume anchors, and `expectations.deformations`
bones:

```json
[{"op": "removeJoint", "joint": "fin_mid", "remap": {"fin_mid_L": "fin_L", "fin_mid_R": "fin_R"}}]
```

Without it the preview reports them as orphaned and the edit is not applied.
A `prims` part whose `params.joints` names the removed joint fails with
`rig.unknownParent` at that pointer. The remap is applied before the edited
recipe is laid out and its rest is checked, so a part that names a surviving
joint through the remap lays out and builds.
A remap that sends two names onto one, or onto a track or pivot that already
exists, fails with `rig.remapCollision`; add `"replace": true` to overwrite the
existing entry. A cyclic or orphaning edit writes nothing.

## Pose and solve limits

`pf rust rig reach RECIPE --spec REACH.json` poses hinge joints at angles or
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
- Solves run in dependency order, so a solve whose target is moved by
  another runs after it. A loop fails with `rig.cycle`; a joint driven by two
  solves fails with `rig.contradiction`.

Every solve reports its `residual`, `converged`, `iterations`,
`activeLimits` and joint angles, and whether the target is reachable. A
solve that stops short returns a finite pose that stays within every limit
and reaches as close as it can. `reachable` says what is proven:

| `reachable` | `proof` | Meaning |
| --- | --- | --- |
| `true` | `solved` | The solve reached the target within `tolerance`. |
| `true` | `withinRange` | The solve stopped short, but a free root can point the exact `reachRange` anywhere, so a pose exists. |
| `false` | `beyondReach` | The target's `distance` from the chain's root is more than `reachRange.max`. |
| `false` | `insideFold` | The target is closer than the limits let the chain fold: `distance` is less than `reachRange.min`. |
| `null` | `null` | Inconclusive: the iterative solve stopped short and nothing proves the target out of reach. Raise `iterations`, or check the active limits. |

`reachRange` is the span of distances from the chain's root that its end
can take. A fixed joint merges the segments either side of it. With one
moving joint left between root and end the range is `exact`: a free joint
folds from the difference of the two segments to their sum, and a hinge
sweeps its limits. Otherwise it is a bound that every chain with those
segment lengths obeys. `withinSpan` is the plain check that `distance` is
no more than the summed bone lengths. It does not prove reachability: a
target inside the span can still be closer than a hinge can fold.

The result's `tracks` are `bone:NAME.rotation` keys for
[direct bone controls](motion-controls.md), so a solved pose can be keyed
into a clip.

## Inspect

`pf rust rig inspect RECIPE --out DIR` adds `limits.png`, a skeleton-only
sheet from front, side and top. It draws each authored joint's axes (orange
x, teal y, ink z) and every limit: hinge arcs from `min` to `max` with the
hinge axis in teal, and swing cones. `rig.json` lists the same limits under
`limits`, in rest-world axes and degrees, with their `source`
(`constraint` or `bendLimits`).

## Version 2 trunk frames and paired items

On a bent or rolled version 2 trunk, mirrored items use the mount's frame
rather than world X. A tip, a part `on` a mirrored part or `onLimb` a
mirrored limb, and their motion capability frames all sit at the mirror
across the lateral axis of their spine mount. Assembly checks every pair with
`rig.reflection` against that plane. A straight trunk, a version 1 recipe or
a mount with `frame: "world"` keeps world X.

## Hang shapes from the tree

A joint's `socket` label makes it a target for `attach --socket` and
`swapTip`. Volumes and membranes hang from joints, stations, sockets or
surfaces through anchors: for example, a sampled profile along a branch, a
girdle at its root or a web between two tips. See
[volumes, membranes and anchors](volumes-and-membranes.md).
