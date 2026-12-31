# Hold on to something

`hold` ([motion op](motion-ops.md)) pins a limb end or carries a bone. Runs after ops/springs; later refinement/copies can change the export.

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

Prop = part with `"joint":true`. Animate prop → both hands, or lead hand → prop → other hand. Dependency order, no cycles. Tracks resume after release; retain released position via track. `ramp` eases in/out.

No limb stretching; hinges respect `bendLimits`. Position miss >1% limb length = `missedHolds`, fails `holds` at finished keys/midpoints. `firmAt`/`worstAt` seconds even for phase ops. Weight <1 or no firm ramp window → `partialHolds` (unmeasured, no failure). Firm boundaries between keys include adjacent keys (default 30 fps); `firmKeys` actual seconds. Align boundaries to keys. Loop-end holds must also be at start; an interior hold starts the loop in its free interval. [Plant/release](motion-fit.md#a-planted-support-across-a-periodic-seam) can cross restart. In-place walks: `scene` travels with body.

`holdGapsM`: skin distance (m; 0 touch/overlap), no gate or scene/shape-free values. Without `at`, bone/limb `capturedTargetGap` = starting grip-to-target-origin gap (recipe units); build `holdTargetGapsM` = same in metres. Not miss, surface gap or all-frame measurement. `reached` refers to captured point, not origin. No clipping detection/prevention or finger closure; use `grip`/tracks.

## Steer position and facing with a helper joint

Animate shape-free helper translation/rotation independently; hold real limb with `turn:true`. Omitted `at` captures initial offset, not origin snap. Even explicit `at` preserves initial relative facing; set starting orientation first (no inferred palm normal).

Small arm rig:

```sh
globberator new --out arm.json
```

Replace three fields in `arm.json`:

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

Helper construction `at`: terminal `rest` in `rig inspect`'s `rig.json`, before floor lift (not `groundedRest` or resolved `rest`/`joint-map.json`). Cages make inspection `rest` post-cage; use uncaged coordinates ([pivot frames](rig-controls.md#override-a-joint-pivot)). Hold `at`: **after-lift rest**. Grip at helper origin = helper `rest` from `rig resolve`; omit for coincident grip or intended offset. Flat/rolling sole: initial facing + measured sole `point` + helper rotation. Scene `turn:true` preserves scene-relative initial facing; finite leg `turn:"sole"` aligns to chosen face at attachment (default without `turn`/`point`).

Position and facing may conflict with limits. `reached` = position only; `turn`/carried object `finalTurnErrorDegrees`/`finalTurnWorstAt` = largest finished facing miss/time; `facingReached` within ~0.57°. Facing miss: check reach, joint axes/limits and terminal orientation or ask less turn. `facingUnmeasured` explains missing measurement (e.g. sliding skin hold). Spineless: direct tracks ([limits](motion-controls.md#start-at-the-rigs-rest-pose)).

## Hold onto skin

`bone:NAME` follows one bone; skin holds follow multiple bones and [shapes](shapes.md):

```json
{"op": "hold", "limb": "hind_L", "to": "skin:log", "at": [0.1, 0.57, 0.68], "turn": true, "end": 2}
```

- **`skin:PART`** is the skin of one part or limb by its uid, with `_L` or `_R` for one of a pair.
  `skin:body` is the trunk, and `skin` is any skin that doesn't move with the limb.
- Nearest rest skin point to `at` stays gripped; `globberator surface` gives exact locations. Without `at`, nearest grip at start before other holds; provide it if another hold moves that skin.
- **Use `turn` for a foot,** so the sole tilts with the surface. Without it, the foot follows the leg except for a finite-scene leg hold with no explicit point, which defaults to sole alignment.
- `turn`/`gap` follow even shape-only skin tilt. `noClearSide`: flat/inverted skin at time, so use bones instead.
- **`rides`** in the report lists the bones that move that skin.
- Follows dents: re-pose after other-limb [soft](soft.md), [pads](pads.md) or bend-following shape. Dent-maker isn't led by its own dent; `pressesIn` measures local pressing depth.
- [Copies](motion-controls.md) play source grips, measured on copy. Skin gives in seconds: faster copy may miss dent; author separate hold. Omitted firm windows don't list grip. `unmeasured` gives reason (e.g. asymmetric mirror).
- `skinFollows`: hold moves influencing skin, which still escapes; choose another location.
- [Loose skin](loose.md) is held still where it is gripped.

## Slide a grip

Give `at` rows of `[time, x, y, z]`, in the op's own time:

```json
{"op": "hold", "limb": "arm_L", "to": "skin:bar", "gap": 0.02, "end": 2,
 "at": [[0, 0.05, 0.55, 0.38], [0.8, 0.1, 0.55, 0.38], [2, 0.22, 0.55, 0.38]]}
```

- Any `to`: skin followed between rows; bone/scene interpolates a smooth line.
- Eases first/last, passes intermediate rows; `"ease":"linear"` even pace.
- **With `turn`, or a carried bone,** the grip turns with the surface as it goes round it.
- `jumps`: nearest skin jumps beyond path travel (hollow/sharp edge); add rows closer to skin.
