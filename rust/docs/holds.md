# Hold on to something

`hold` [op](motion-ops.md) after ops/springs; later refinements/copies may change result.

```json
"ops":[{"op":"hold","bone":"bar","to":"scene","end":2},
       {"op":"hold","limb":"arm_L","to":"bone:bar","turn":true,"end":2},
       {"op":"hold","limb":"arm_R","to":"bone:bar","start":0.6,"end":1.6,"ramp":0.2}]
```

- `limb`: solve joints; `bone`: carry rigid bone (prop requires joint:true).
- `to`: `bone:NAME`, limb key (its end), `skin:PART`/`skin`, `scene` fixed world, `scene:NAME` [finite object](motion-environment.md#hold-directly-onto-an-object).
- `at`: rest-frame target point (default captured current grip at start), [time,x,y,z] rows slide; finite scene uses {face,point}. `point`: end/carried bone gripping point, absolute rest position; default origin, leg sole on skin/finite object.
- `turn:true` preserves relative facing; carried bone always does. Finite scene leg `turn:"sole"` aligns rest sole/projected heading within limits; default only when turn/point absent; explicit true/false/custom point preserves authored orientation. Skin `gap` recipe units default 0.
- Dependency order; cycles refused; tracks resume on release. No stretching; bendLimits respected.

`missedHolds`: position miss >1% limb length fails holds at saved keys/mids. `firmAt/worstAt/firmKeys` seconds even phases; weight<1/no firm ramp window → `partialHolds` unmeasured; between-key firm boundaries include adjacent keys (default 30fps). Loop-end hold also at start; interior starts free. [Plant/release](motion-fit.md#a-planted-support-across-a-periodic-seam) wrap; in-place scene travels with body. `holdGapsM` skin distance m (0 touch/overlap), nongating, no scene/shapefree values. Omitted at for bone/limb: `capturedTargetGap` start grip→target origin recipe units; build `holdTargetGapsM` metres, not miss/surface/all-frame measurement. `reached` captured point not origin. No clipping/finger closure.

## Steer position and facing with a helper joint

Shape-free helper independently keyed; limb hold turn:true. Omit at captures offset; explicit at still preserves initial relative facing (no palm inference). Example fragments in existing recipe:

```json
"skeleton":{"joints":[{"id":"guide","parent":"root","at":[0.1187,0.0541,0.34],
 "constraint":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-1,1],[-1,1],[-1,1]]}}]},
"motion":{"clips":{"facing":{"from":"rest","length":2,"loop":false,"ground":false,
 "tracks":{"bone:guide.translation":[[0,0,0,0],[1,0.05,0.12,0.06],[2,0,0,0]],
 "bone:guide.rotation":[[0,0,0,0],[1,0,40,0],[2,0,0,0]]},
 "ops":[{"op":"hold","limb":"arm_L","to":"bone:guide","end":2,"turn":true}]}}}
```

Helper construction at = terminal `rest` in `rig inspect` rig.json before floor lift (not groundedRest/resolved rest/joint-map); cage inspection rest post-cage, use uncaged [pivot frames](rig-controls.md#override-a-joint-pivot). Hold at = after-lift rest; helper origin from rig resolve. Sole facing uses the initial facing, measured sole point and helper rotation. `reached` position only; `finalTurnErrorDegrees/finalTurnWorstAt` max saved facing miss/time; `facingReached` ~.57°; `facingUnmeasured` e.g. sliding skin. Spineless [direct track limits](motion-controls.md#start-at-the-rigs-rest-pose).

## Hold onto skin

`{"op":"hold","limb":"hind_L","to":"skin:log","at":[0.1,0.57,0.68],"turn":true,"end":2}`

Skin follows bones/[shapes](shapes.md), part/limb UID+sided suffix, skin:body trunk, skin any skin not moved by limb. Nearest rest skin to at (`surface` exact locations); omitted at nearest start before other holds. Turn/gap follow even shape-only tilt; no turn = follows limb. `noClearSide` flat/inverted skin; `rides` bones. Repose after other-limb soft/pad/bend dents; dent-maker not led by own dent, `pressesIn` depth. Copies replay source grips measured on copy, dent timing seconds; no firm window not listed, `unmeasured` reason (e.g. asymmetric mirror). `skinFollows` influenced skin escapes. [Loose](loose.md) patch held still.

## Slide a grip

`at:[[0,0.05,0.55,0.38],[0.8,0.1,0.55,0.38],[2,0.22,0.55,0.38]]`: op time, any to. Skin stays on surface, bone/scene smooth line; ease first/last, pass interior; ease:linear even pace. Turn/carried follows surface orientation. `jumps`: nearest skin jumps beyond path, add closer rows.
