# Hold on to something

A [hold op](motion-ops.md) runs after ops and springs. Later refinements or copies may change the result.

```json
"ops":[{"op":"hold","bone":"bar","to":"scene","end":2},
       {"op":"hold","limb":"arm_L","to":"bone:bar","turn":true,"end":2},
       {"op":"hold","limb":"arm_R","to":"bone:bar","start":0.6,"end":1.6,"ramp":0.2}]
```

- `limb` solves the joints in a limb. `bone` carries a rigid bone. A prop requires `joint:true`.
- `to` accepts `bone:NAME`, a limb key (its end), `skin:PART` or `skin`, `scene` (fixed world point), or `scene:NAME` ([finite object](motion-environment.md#hold-directly-onto-an-object)).
- `at` is a target point in the rest frame. By default, the hold captures the grip's position when it starts. Rows of [time,x,y,z] slide the grip. A finite scene object uses {face,point}.
- `point` is the absolute rest position of the gripping point on the end or carried bone. The default is the bone origin, except a leg holding skin or a finite object uses its sole.
- `turn:true` preserves relative facing. A carried bone always preserves facing. On a finite scene object, a leg's `turn:"sole"` aligns the rest sole while preserving projected heading, within joint limits. This is the default only if both `turn` and `point` are absent. Explicit true, false or a custom point preserves authored orientation.
- Skin `gap` is measured in recipe units and defaults to 0.

Holds run in dependency order. Cycles are refused. Tracks resume on release. Holds do not stretch limbs and respect `bendLimits`.

`missedHolds` reports a position miss exceeding 1% of limb length. This fails the hold check at saved keys and their midpoints. `firmAt`, `worstAt` and `firmKeys` use seconds, even for phase-based motion. Weight below 1 or no firm ramp window produces an unmeasured `partialHolds` entry. A firm boundary between keys includes the adjacent keys (default 30 frames per second).

A hold at the end of a loop must also occur at its start. An interior hold starts free. [Plant/release](motion-fit.md#a-planted-support-across-a-periodic-seam) can wrap. For in-place motion, the scene travels with the body.

`holdGapsM` measures the distance to skin in metres. Zero means touching or overlap. It does not affect pass/fail results and is unavailable for scene or shape-free holds. When `at` is omitted for a bone or limb, `capturedTargetGap` gives the starting gap from grip to target origin in recipe units. The build's `holdTargetGapsM` gives this in metres. It is not a measurement of a miss, surface gap or every frame. `reached` refers to the captured point, not the origin. A hold does not avoid clipping or close fingers.

## Steer position and facing with a helper joint

Key a shape-free helper independently and hold the limb with `turn:true`. Omitting `at` captures the offset. Even an explicit `at` preserves initial relative facing; the solver does not infer palm orientation. Example fragments in an existing recipe:

```json
"skeleton":{"joints":[{"id":"guide","parent":"root","at":[0.1187,0.0541,0.34],
 "constraint":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-1,1],[-1,1],[-1,1]]}}]},
"motion":{"clips":{"facing":{"from":"rest","length":2,"loop":false,"ground":false,
 "tracks":{"bone:guide.translation":[[0,0,0,0],[1,0.05,0.12,0.06],[2,0,0,0]],
 "bone:guide.rotation":[[0,0,0,0],[1,0,40,0],[2,0,0,0]]},
 "ops":[{"op":"hold","limb":"arm_L","to":"bone:guide","end":2,"turn":true}]}}}
```

For helper construction, `at` uses the terminal `rest` in the `rig inspect` output rig.json before floor lift. Do not use `groundedRest`, resolved rest or joint-map.json. Cage inspection reports post-cage rest; use uncaged coordinates ([pivot frames](rig-controls.md#override-a-joint-pivot)).

The hold's `at` uses rest after floor lift; get the helper's origin from `rig resolve`. Sole facing uses the initial facing, measured sole point and helper rotation.

`reached` measures position only. `finalTurnErrorDegrees` and `finalTurnWorstAt` report the largest saved facing error and its time. `facingReached` means within about 0.57°. `facingUnmeasured` explains missing measurements, such as a sliding skin hold. Spineless rigs have [direct track limits](motion-controls.md#start-at-the-rigs-rest-pose).

## Hold onto skin

`{"op":"hold","limb":"hind_L","to":"skin:log","at":[0.1,0.57,0.68],"turn":true,"end":2}`

Skin follows bones and [shapes](shapes.md). Use a part or limb UID with a side suffix; `skin:body` is the trunk and `skin` selects any skin not moved by the holding limb.

The hold attaches to the nearest rest skin point to `at` (`surface` returns exact locations). Omitting `at` captures the nearest point at the start, before other holds. `turn` and `gap` follow even a tilt caused only by a shape. Without `turn`, the grip follows the limb. `noClearSide` reports flat or inverted skin. `rides` lists the influencing bones.

The hold reposes after soft, pad or bend dents caused by another limb. A dent-maker is not led by its own dent; `pressesIn` reports depth. Copies replay source grips and measurements use the copied clip. Dent timing is in seconds. A grip without a firm window is omitted; `unmeasured` explains why (for example, an asymmetric mirror). `skinFollows` means the influenced skin escapes. A [loose](loose.md) patch is held still.

## Slide a grip

`at:[[0,0.05,0.55,0.38],[0.8,0.1,0.55,0.38],[2,0.22,0.55,0.38]]`

These rows use op time and work with any `to`. A skin grip stays on the surface; a bone or scene grip moves along a smooth line. The first and last rows ease, and the motion passes through intermediate rows. Set `ease:linear` for an even pace. With `turn`, a grip follows surface orientation; a carried bone always does. `jumps` means the nearest skin jumps farther than the path moves; add rows nearer the surface.
