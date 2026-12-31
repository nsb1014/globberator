# Hold on to something

`hold` is one of the [motion ops](motion-ops.md). It keeps a limb's end on a bar, a wall, another limb or anything else with a bone. It
runs after other ops and springs; later refinement and copies can change the exported pose.

```json
"ops": [
  {"id": "bar", "op": "hold", "bone": "bar", "to": "scene", "end": 2},
  {"id": "left", "op": "hold", "limb": "arm_L", "to": "bone:bar", "end": 2, "turn": true},
  {"id": "grab", "op": "hold", "limb": "arm_R", "to": "bone:bar", "start": 0.6, "end": 1.6, "ramp": 0.2}
]
```

| Key | Meaning |
| --- | --- |
| `limb` or `bone` | A limb that turns its joints to keep its grip, or one bone carried rigidly, such as a prop. |
| `to` | `bone:NAME`, a limb key for that limb's end, `skin:PART` or `skin` for a [surface](#hold-onto-skin), `scene` for a fixed place in the clip, or `scene:NAME` for a finite [scene object](motion-environment.md#hold-directly-onto-an-object). |
| `at` | The place held, as a rest-frame point. Left out, it is wherever the grip is when the hold starts. Rows of `[time, x, y, z]` [slide](#slide-a-grip) it. For `scene:NAME`, give `{"face":"+y","point":[0,0]}` instead. |
| `point` | The gripping point on the limb's last bone or on the carried bone, as a rest-frame point. The default is that bone's own position, or a leg's sole when it holds skin or a finite scene object. |
| `turn` | `true` keeps the end's direction on the thing held too, like a hand that can't roll on the bar. A carried bone always keeps it. For a leg on a finite scene object, `"sole"` additionally aligns the rest sole with the face on attachment, preserving the projected heading, within the same joint limits. That is also the default if both `turn` and `point` are omitted; explicit `true`, `false` or a custom `point` (without `turn`) keeps authored orientation intent. |
| `gap` | With `skin`, how far out from the surface the grip stays, in recipe units. The default is 0. |

A prop is a part with `"joint":true`. Animate it and let both hands
follow; or lead with one hand, hold the prop to it, and the other hand to
the prop. Holds run in dependency order; cycles are refused. After release,
tracks resume: a prop stays at the released position only if its track
puts it there. Use `ramp` to ease in/out.

Limbs never stretch; hinges stay within `bendLimits`. A positional grip
more than 1% of limb length off is `missedHolds` and fails `holds`.
The finished clip's position is measured at saved keys and between them.
If the grip reaches within the limit on saved frames but misses between them,
higher `motion.fps` can reduce the interpolation error. Looping clips with a
sliding hold save at least 65 keys (64 intervals), or more at higher fps.
`firmAt` and `worstAt` are seconds even for phase-based ops. Weight <1,
or ramps leaving no firm window, give `partialHolds` (unmeasured, no failure).
At 30 fps (default), firm times between keys include the neighbouring key
on either side; `firmKeys` lists actual seconds. Align boundaries to keys
for exact timing. Loop-end holds must also be present at the start. To keep
one hold inside a loop, author the clip starting in its free interval; for a
planted foot, [plant and release events](motion-fit.md#a-planted-support-across-a-periodic-seam)
can cross the restart.
On an in-place walk, `scene` moves with the body.

`holdGapsM` measures skin-to-skin distance in metres (0 = touch or overlap),
not a gate. No such surface gap is reported for scene or shape-free bones.
For a bone or limb target without `at`, `capturedTargetGap` in the hold report
is the distance from the grip to the target joint's origin in the captured
starting pose, in recipe units. `build` prints the same captured gap in metres
as `holdTargetGapsM`. It is not a miss, a surface gap or a measurement of all
frames: `reached` means the captured point was reached, not the joint's origin.
A hold doesn't detect or prevent clipping or close fingers; use `grip` or tracks
to close digits.

## Steer position and facing with a helper joint

For a moving palm, wrist or sole, animate a **shape-free helper joint** and hold
the real limb to it with `turn:true`. Without `at`, the hold captures the
starting offset from the helper, instead of snapping the grip onto its origin.
Even with explicit `at`, `turn:true` preserves the starting relative orientation:
it does not infer a palm normal or force an arbitrary facing from a position
alone. Match the starting facing first. The helper's translation and
rotation are independent authored tracks; it carries no clay.

Start a small arm rig with the installed CLI:

```sh
globberator new --out arm.json
```

Set these three fields in `arm.json`, leaving the other fields as they are:

```json
{
  "limbs": [{"uid": "arm", "mount": {"bind": ["r0", "r1", 0.8], "theta": -20, "depth": 0.7},
    "segments": [[0.02, -0.18, -0.06], [0, -0.18, 0.08], [0, -0.05, 0.02]], "radii": [0.05, 0.04, 0.03, 0.025], "tip": null,
    "articulation": {"each": {"type": "swing", "axis": [0, -1, 0], "up": [0, 0, 1], "cone": 100, "twist": [-80, 80]}}}],
  "skeleton": {"joints": [{"id": "guide", "parent": "root", "at": [0.1187, 0.0541, 0.34],
    "constraint": {"type": "free", "forward": [0, 0, 1], "up": [0, 1, 0], "translation": [[-1, 1], [-1, 1], [-1, 1]]}}]},
  "motion": {"clips": {"facing": {"from": "rest", "length": 2, "loop": false, "ground": false,
    "tracks": {"bone:guide.translation": [[0, 0, 0, 0], [1, 0.05, 0.12, 0.06], [2, 0, 0, 0]],
      "bone:guide.rotation": [[0, 0, 0, 0], [1, 0, 40, 0], [2, 0, 0, 0]]},
    "ops": [{"id": "h", "op": "hold", "limb": "arm_L", "to": "bone:guide", "start": 0, "end": 2, "turn": true}]}}}
}
```

```sh
globberator rig inspect arm.json --out rig
globberator build arm.json --clips facing --out facing
globberator try arm.json --clip facing --paths arm_L
```

For another rig, use the terminal joint's `rest` in `rig inspect`'s
`rig.json` for the root-parented helper's construction `at`. This is recipe
space **before** floor lift, not `groundedRest` or the `rest` in
`rig resolve` or `joint-map.json`. With a cage, inspection `rest` is
post-cage; use the uncaged coordinates for construction
([pivot frames](rig-controls.md#override-a-joint-pivot)).
The hold's own `at`, if needed, uses the **after-lift rest frame**. To put
the grip at the helper origin, copy the helper's `rest` from `rig resolve`
into the hold's `at`; omit it only when the grip already coincides or when
you want to keep the starting offset. To maintain a flat
planted sole while the body moves or roll the foot on purpose, choose the
initial sole facing, use its measured sole as `point`, and animate the
helper accordingly. A scene hold with `turn:true` instead keeps the initial
scene-relative orientation. With a named finite object, `turn:"sole"` for a leg additionally aligns its sole to the chosen face at attachment (the default when neither `turn` nor `point` is supplied).

Position and orientation can be incompatible with tight joint limits.
Inspect actual reach, joint axes and the exported terminal orientation.
`reached` covers position only. For a hold with `turn`, or a carried object,
`finalTurnErrorDegrees` and `finalTurnWorstAt` give the largest facing miss
in the finished clip and when it happens, and `facingReached` is true within
about 0.57°. If position is reached but facing isn't, check the joint limits
along the limb, or ask for less turn. `facingUnmeasured` says why facing
couldn't be measured, such as a hold that slides over skin.
For a spineless rig, use direct tracks
([route limits](motion-controls.md#start-at-the-rigs-rest-pose)).

## Hold onto skin

`bone:NAME` follows one bone. A back that bends, a belly that breathes or a cheek that fills
moves with several bones and with [shapes](shapes.md), so hold the skin itself:

```json
{"op": "hold", "limb": "hind_L", "to": "skin:log", "at": [0.1, 0.57, 0.68], "turn": true, "end": 2}
```

- **`skin:PART`** is the skin of one part or limb by its uid, with `_L` or `_R` for one of a pair.
  `skin:body` is the trunk, and `skin` is any skin that doesn't move with the limb.
- **The grip goes to the point of the skin nearest `at`,** at rest, and stays on that point. `at`
  only has to be close: `globberator surface` gives exact places. Without `at` it is the
  point nearest the grip when the hold starts, before any other hold moves it. If another
  hold brings that skin to the hand, give `at`.
- **Use `turn` for a foot,** so the sole tilts with the surface. Without it, the foot follows the leg except for a finite-scene leg hold with no explicit point, which defaults to sole alignment.
- **`turn` and `gap` follow the skin itself,** also where a shape tilts it and no bone moves.
  `noClearSide` in the report gives a time when the skin was squeezed flat or inside out there,
  so the bones were used instead.
- **`rides`** in the report lists the bones that move that skin.
- **The grip goes along with a dent.** Where another limb presses [soft skin](soft.md), a [pad](pads.md) goes flat or a
  shape follows a bend, the clip is posed once more with that known. A limb that makes the dent itself isn't led by it, and
  `pressesIn` says how far it presses the skin in at that place.
- **A [copy](motion-controls.md) plays the grips of its source,** and is measured as itself. Skin gives way in seconds,
  so a copy that is much faster can miss a dent. If it does, give the hold a clip of its own. A copy that
  leaves out all of a firm grip doesn't list it. `unmeasured` says why a grip
  can't be measured, such as a mirror image of a body whose sides differ there.
- **`skinFollows`** in the report means that the skin still moves away, because the hold changes what moves it. Hold another place.
- [Loose skin](loose.md) is held still where it is gripped.

## Slide a grip

Give `at` rows of `[time, x, y, z]`, in the op's own time:

```json
{"op": "hold", "limb": "arm_L", "to": "skin:bar", "gap": 0.02, "end": 2,
 "at": [[0, 0.05, 0.55, 0.38], [0.8, 0.1, 0.55, 0.38], [2, 0.22, 0.55, 0.38]]}
```

- **It works with any `to`.** On skin, the grip stays on the surface between the rows. On a bone or the
  scene it goes from row to row in a smooth line.
- **It eases out of the first row and into the last.** A hold and its path that span a whole looping
  clip at full weight, without a ramp or explicit `ease`, instead continue smoothly across the
  restart when the last point agrees with the first within 1% of limb length
  (plus the baked root travel for `scene`; a carried bone uses body length).
  Both authored endpoints remain unchanged and are measured.
  A planted grip has a zero path tangent at the restart; unmatched ends keep their endpoint easing.
  Explicit `"ease": "smooth"` keeps the endpoint ease; `"ease": "linear"` keeps an even pace between rows.
- **With `turn`, or a carried bone,** the grip turns with the surface as it goes round it.
- **`jumps`** in the report gives a time when the nearest skin moved much further than the path did,
  as across a hollow or round a sharp edge. Add rows closer to the skin there.
