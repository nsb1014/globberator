# Swing with real weight

Optional physics bake for authored motion, using selected solid mass proxies. The correction is editable. This does not solve gait or balance.

```sh
globberator motion swing RECIPE --clip carried --part fore --limp --hits body,ground --out DIR
```

`--part` accepts a limb, chained part or bone. An unsided name selects both sides. Unselected descendants move rigidly with their selected ancestor. Select independently animated descendants too.

## Use it, or a spring?

A `dynamics` spring is editable across clips. Swing replaces the springs for selected parts in the clip and uses `scale.metersPerUnit`, [mass](mass.md), gravity and inertia.

## Set how it moves

- `--freq` is the tracking frequency in Hz (default 2). Higher frequency follows authored motion more firmly.
- `--damping` defaults to 0.3. At 0.1 the part oscillates; at 1 it settles without overshoot.
- `--limp` disables powered tracking but stabilizes axial twist.
- `--most` limits departure in degrees (default 60). Limp parts have no default limit; held-body mode defaults to 60.
- Tracking supports the rest weight. Acceleration, turns and tipping cause deviations. Undeclared [joint ranges](skeleton.md) are zero; an authored pose outside a range does not extend it. Near resonance, swing amplitude grows.

## Let the whole body hang or give way

`--held` replaces `--part` and pins bones or ends to their authored trajectory and height for the whole clip. A held support can pull and push but supplies no twisting torque. Held feet are not ordinary push-only ground contacts.

`--within` sets the position tolerance in metres (default 0.002 times creature size). The angular tolerance is 1°. Saved keys and midpoints are checked; higher frame rates may improve a midpoint miss. `skinMovesM` measures skin movement near the pin, not bone drift. A one-shot begins settled at anchor speed, without rotation. Body movement is editable in recipe units and parent axes. Held mode does not support `--hits` or fluid loads.

## Let it land on something

`--hits body,ground` accepts comma-separated parts or `bone:NAME`; unsided names select both sides. Include the swinging part to test its own and mirrored collisions. `--gap` is the clearance in metres (default 0); a negative value permits sinking. `--friction` is dimensionless (default 0.5); 0 slides, 1 is high grip.

The bake uses rigid convex proxies and fixed, nondeforming obstacles. There is no bounce. Rest overlap is allowed but cannot deepen. `contact.png` shows proxy shapes; `hits.skin` measures saved skin.

- `pushes`: contact pair, time and maximum normal push `mostFrameN` in newtons, averaged over the frame without friction.
- `skin`: deepest overlap before and after. `apartWhilePushedM` is the gap while proxies push. `itsOwn` identifies pieces of the same part.
- `met:false`: no hit.
- `passThroughAsThin`, `passThroughAsJoined`, `passThroughAsBuried`: no usable proxy because skin is thin or small, joined at rest, or deeply overlapping.

Crowded cases are cut off after about 20 seconds. [Motion touch](touch.md) can measure contact at all exported LODs.

## What throws it

Upstream springs, glides and the body path carry the links. Straight constant-speed travel does not cause acceleration. Curved or drifting laps and one-shot starts and stops do. An already-moving one-shot assumes previous travel.

Loops must settle. A small `--most` can cause repeated hits and nonconvergence. Contact loops may need powered tracking or a one-shot. Damping and frequency alter resonance. A correction for a small residual is reported as `loop.settled:false` and `closedByDeg`; pushes then describe one lap, not equilibrium.

## Read the answer

- `pieces`: mass, peak departure and time, `atLimit` share, and animated descendants `takenAsFixed`.
- `pull`: peak pull in newtons and multiples of weight. Held mode reports the simulated `most` and saved `savedMost`; the latter describes the result after baking.
- `held`, `bodyMoves`: position, orientation and skin errors, times, tolerance and body displacement.
- `loop`, `body`, `roundsToRepeat`: convergence for held, hits or fluid modes; saved held seam, path and repeat rounds.
- `insteadOf`: springs replaced.
- `saved`: rebuilt errors and range excursions at keys and midpoints. A `solverPutBackDeg` above 1–2° suggests increasing damping or frequency.
- `hits`, `contact`, `next`: obstacles, a quick scan of remaining ground or body overlap, and suggestions.

## Try it and change it

`motion.corrections` contains editable keys. Delete them to undo. Rerun after changing motion, weight or shape. The same clip and parts replace a previous correction; `--id` names an alternate.

`globberator try DIR/recipe.json --against RECIPE --clip walk`

## What it leaves out

Unnamed obstacles are not solved. `contact` samples the whole skin at frames and only checks the ground in ground intervals ([touch](touch.md), [audit](motion-audit.md), [clear](clear.md) with a separate ID). Naming a leg in `--part` does not preserve its support, and the kinematic carrier does not react to swing. Estimate [balance](balance.md) separately.

Tissue deformation needs a separate [soft](soft.md) area. Sliding or resizing selected joints are unsupported. Uncertain mass from open or crossing skin requires corrected geometry or `physics.parts` mass. Ordinary swing uses gravity, not fluid drag.

## Optional water or air loads

`globberator motion swing RECIPE --clip swim --part fin --medium water --in-place --velocity 0,0,1 --out DIR`

The [fluid](fluid.md) options are `--medium`, `--density`, `--normal`, `--tangent`, `--flow`, `--velocity`, `--in-place`, `--columns` and `--voxel`. Swing uses 240 columns by default. It refuses rotating laps, ground intervals, holds, plants, locks, balance-support motion, hits, held mode, uncertain closed mass or volume, and animated scale.

The frozen unsprung skin loads are mapped once to the nearest selected ancestor. Force acts at the simulated centre of mass plus the reference centre-of-mass moment. Powered tracking offsets gravity minus buoyancy, not drag. Limp motion has no such compensation. Different mass and volume centres may create torque at neutral buoyancy. Carrier loads are reported, not solved. Pull subtracts simulated-link fluid impulse. A one-shot settles under the first wrench; loops converge.

`fluid.reference` is frozen; `fluid.candidate` measures the rebuilt answer without feedback. `trackingBuoyancy` reports weight and centres; `appliedSelectedImpulseNs` reports the impulse; `savedSkin` reports displacement. There is no dynamic drag on extra swing (editable damping approximates this), CFD, measured lift or controller. Normal previews have no fluid-load-bake cost.
