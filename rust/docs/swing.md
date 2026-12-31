# Swing with real weight

Optional selected solid mass-proxy physics bake of authored motion; editable correction. Not gait/balance.

```sh
globberator motion swing RECIPE --clip carried --part fore --limp --hits body,ground --out DIR
```
--part limb/chained part/bone; unsided both. Unselected descendants rigid with selected ancestor; independently animated descendants must be selected too.

## Use it, or a spring?

dynamics spring editable across clips; swing replaces selected clip springs, uses scale.metersPerUnit/[mass](mass.md)/gravity/inertia.

## Set how it moves

- --freq tracking Hz default2, higher firmly follows authored. --damping=.3 (.1 oscillates, 1 no overshoot).
- --limp no powered tracking, stabilized axial twist; --most departure degrees default60, unlimited limp parts, 60 held-body.
- Tracking supports rest weight; acceleration/turn/tip deviate. [Ranges](skeleton.md) undeclared zero, authored excess doesn't extend. Near resonance, swing amplitude grows.

## Let the whole body hang or give way

--held replaces --part: pin bones/ends to authored trajectory/height all clip, pull+push not twisting torque; held feet not unilateral ground. --within metres default .002×creature size; angle1°. Saved frame/mid checks; higher fps may improve mid miss. skinMovesM skin near pin not bone drift. One-shot starts settled at anchor speed/no rotation; body moves editable recipe units parent axes. No --hits/fluid in held mode.

## Let it land on something

--hits body,ground named parts/bone:NAME comma-separated, unsided both; include swinging part for its own/mirror collision. --gap metres default0 (negative sink), --friction=.5 dimensionless (0 slide/1 high). Rigid convex proxies, static nondeforming obstacles/no bounce; rest overlap allowed not deepen. contact.png proxies, hits.skin saved skin.
- pushes pair/time/mostFrameN normal N averaged frame, no friction.
- skin deepest overlap before/after, apartWhilePushedM gap during proxy push, itsOwn same part.
- met false no hit; passThroughAsThin/AsJoined/AsBuried no proxy thin/small, joined at rest, deep overlap.
Crowded cutoff ~20s. [motion touch](touch.md) all exported LODs.

## What throws it

Upstream springs/glides and path carry links; straight constant travel no acceleration, curved/drifting laps/one-shot starts/stops do. Already-moving one-shot assumes previous travel.
Loops settle; small --most can hit/nonconverge, contact loops may need powered/one-shot; damping/freq alter resonance. Small residual corrected loop.settled:false/closedByDeg; pushes then one lap not equilibrium.

## Read the answer

- pieces mass/peak departure+time/atLimit share/animated descendants takenAsFixed.
- pull peak N and weight ratio; held most simulated/savedMost saved (prefer saved).
- held/bodyMoves position/orientation/skin errors/time/tolerance/displacement; loop/body/roundsToRepeat convergence held/hits/fluid, saved held seam, path/repeat rounds.
- insteadOf springs replaced; saved rebuilt frame/mid error/range excursions; solverPutBackDeg >1–2° suggests raise damping/freq.
- hits/contact/next obstacles, quick residual ground/body overlap/suggestions.

## Try it and change it

`motion.corrections`: editable keys; delete undo, rerun altered motion/weight/shape; same clip/parts replaces, --id alternate. `globberator try DIR/recipe.json --against RECIPE --clip walk`.

## What it leaves out

Unnamed obstacles unsolved; contact samples whole skin frames, ground in ground intervals only ([touch](touch.md)/[audit](motion-audit.md)/[clear](clear.md) separate ID). Selecting a leg with --part does not preserve support, and the kinematic carrier does not react ([balance](balance.md) separately). Separate [soft](soft.md) tissue. No sliding/resizing selected joint; uncertain mass from open/crossing skin requires geometry or physics.parts mass. Ordinary swing gravity/no fluid drag.

## Optional water or air loads

`globberator motion swing RECIPE --clip swim --part fin --medium water --in-place --velocity 0,0,1 --out DIR`.
[Fluid](fluid.md) options medium/density/normal/tangent/flow/velocity/in-place/columns/voxel, swing columns240. Refuses rotating laps, ground, holds/plants/locks/balance-support, hits/held, uncertain closed mass/volume, animated scale.
Frozen unsprung skin reference loads mapped once to nearest selected ancestor, force simulated COM + reference COM moment. Powered offsets gravity−buoyancy not drag, limp no compensation; mass/volume centres may torque at neutral buoyancy. Carrier loads reported not solved; pull subtracts simulated-link fluid impulse. One-shot settles first wrench, loops converge.
fluid.reference frozen, fluid.candidate rebuilt no feedback; trackingBuoyancy weight/centres, appliedSelectedImpulseNs impulse, savedSkin displacement. No dynamic drag extra swing (editable damping), CFD/measured lift/controller. Normal previews no load cost.
