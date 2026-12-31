# Swing with real weight

Optional `motion swing`: selected parts or held-body secondary physics bake using solid mass proxies, editable corrections. Rest follows authored motion; no gait/balance solve.

```sh
globberator motion swing RECIPE --clip walk --part tail --out DIR
globberator motion swing RECIPE --clip carried --part fore_L --limp --out DIR
globberator motion swing RECIPE --clip carried --part fore --limp --hits body,ground --out DIR
globberator motion swing RECIPE --clip hang --held hand_L --out DIR
```

`--part` takes a limb, chained part or bone; an unsided name selects both sides. Unselected descendants are treated as one rigid lump with their selected ancestor. Select independently animated descendants too.

## Use it, or a spring?

`dynamics` spring: cheap editable across clips. Swing: scale/inertia/gravity (e.g. heavy tail deceleration); replaces selected springs for clip. Set `scale.metersPerUnit`, check [mass](mass.md).

## Set how it moves

| Option | Meaning |
| --- | --- |
| `--freq` | Tracking frequency in Hz; 2 by default, higher follows the authored pose more firmly. |
| `--damping` | Default 0.3; 0.1 oscillates, 1 settles without overshoot. |
| `--limp` | No powered tracking; hangs like a rope, with stabilized axial twist. |
| `--most` | Peak departure from authored pose in degrees; default 60, unlimited for limp parts, 60 for held-body mode. |

Illustrative limp frequency: 1m ~0.6Hz, 25cm ~1.2Hz, 4m ~0.3Hz; powered 2–4×. Near resonance swings grow. Tracking pose supports rest weight; acceleration/turn/tip cause deviations. [Joint ranges](skeleton.md): undeclared zero, out-of-range authored pose doesn't extend them.

## Let the whole body hang or give way

`--held` replaces `--part`: pins ends/bones to authored trajectory/height for whole clip. `--freq 1` yields more than 2; `--limp` loose within limits/`--most`.

- `--within 0.001` sets positional tolerance in metres (default 0.002 × creature size), with 1° angular tolerance. Actual saved clip is checked at frames and midpoints; higher fps can improve a between-key miss. `skinMovesM` reports skin movement near the pinned joint, not bone drift.
- The anchor can pull as well as push, but does not supply twisting torque; the body can hang down from a single grip. Held feet aren't ordinary unilateral floor contacts. `motion balance` with/without `--held` estimates these alternatives.
- A one-shot begins hanging settled, at anchor speed without rotation. Body translations appear as `moves` in the editable correction (recipe units, parent axes). No `--hits` or fluid combination.

## Let it land on something

`--hits body,ground`: rigid proxies for named part(s), both sides, `bone:NAME`, comma-separated. Include swinging part (e.g. `--hits head,ear`) for own/mirrored collisions.

| Option | Meaning |
| --- | --- |
| `--gap` | Contact clearance in metres, default 0. Negative permits intentional sink. |
| `--friction` | Dimensionless coefficient, default 0.5; 0 slides, 1 high grip. |

Rigid convex per-bone proxies; fixed nondeforming obstacles, no bounce. Rest overlaps allowed but cannot deepen. `hits.skin` = actual saved skin, `contact.png` = proxy shapes.

| Field in `hits` | Meaning |
| --- | --- |
| `pushes` | Contact pair/time, maximum normal push `mostFrameN` (N averaged across frame, without friction). |
| `skin` | Actual deepest overlap before/after; `apartWhilePushedM` measures gap while proxies push; `itsOwn` denotes same-part pieces. |
| `met` | False if no hit. |
| `passThroughAsThin` / `passThroughAsJoined` / `passThroughAsBuried` | Proxy unavailable (thin/small), joined at rest or too deeply overlapping to determine separation. |

Overlap: `next` may suggest gap; `motion touch GLB --between A,B --lod all` checks export tiers. Crowded cases cut off ~20s; select reachable obstacles.

## What throws it

Upstream pose incl. springs/glides + world path carry links. Straight constant travel no acceleration; curved/drifting laps, one-shot starts/stops do. Already-moving one-shot assumes previous travel.

Loops must settle; raise damping/change frequency away from resonance. Small `--most` can strike repeatedly/nonconverge. Contact loops may need powered tracking or one-shot. Small residual corrected `loop.settled:false`/`closedByDeg`; pushes then from one lap, not periodic equilibrium.

## Read the answer

| Field | Meaning |
| --- | --- |
| `pieces` | Mass, peak departure/time, fraction `atLimit`, and animated descendants `takenAsFixed`. |
| `pull` | Peak pull N and multiples of weight. Held-body mode gives simulated `most` and saved `savedMost`; prefer saved if they differ. |
| `held`, `bodyMoves` | Held bone position/orientation/skin errors, times, tolerance and body displacement. |
| `loop`, `body`, `roundsToRepeat` | Convergence for held/hits/fluid, saved held seam, path following, and repeat rounds. |
| `insteadOf` | Springs replaced. |
| `saved` | Rebuilt candidate at frames/midpoints, error and limit excursions. Large `solverPutBackDeg` (more than 1–2°) suggests raising damping/frequency. |
| `hits`, `contact`, `next` | Named obstacle results, quick remaining body/ground overlap scan and suggestions. |

## Try it and change it

```sh
globberator try DIR/recipe.json --against RECIPE --clip walk
```

`motion.corrections`: editable bone keys; delete to undo, rerun after motion/weight/shape changes. Same clip/parts replace; `--id` names alternate.

## What it leaves out

- Unnamed obstacles aren't solved; `contact` only samples full skin at frames, ground only in ground intervals. [Touch](touch.md), [audit](motion-audit.md) and optional [clear](clear.md) (separate ID) diagnose/repair remaining overlaps.
- Ground support is not automatically preserved when naming a leg with `--part`. The kinematic carrier does not react to the swing. [Balance](balance.md) estimates loads separately.
- Soft contact requires separate [soft](soft.md) deformation. A rigid proxy doesn't predict tissue compression.
- A sliding or resizing selected joint is unsupported. Uncertain mass (open/crossing skin) requires corrected geometry or explicit `physics.parts` mass. Ordinary swing has gravity, no fluid drag.

## Optional water or air loads

Free clip: frozen one-way fluid loads on selected solid links:

```sh
globberator motion swing RECIPE --clip swim --part fin --medium water --in-place --velocity 0,0,1 --out DIR
globberator motion swing RECIPE --clip fly --part wing --medium air --in-place --flow 0,0,-3 --freq 3 --damping 0.7 --out DIR
```

See [fluid](fluid.md) for shared `--medium`, `--density`, `--normal`, `--tangent`, `--flow`, `--velocity`, `--in-place`, `--columns`, `--voxel` units and meanings (swing defaults to 240 columns for mass). The load bake refuses rotating world laps, grounded intervals, holds/plants/locks/balance-support motion, `--hits`, `--held`, uncertain closed volume/mass and animated scale.

Reference unsprung skin loads mapped once to nearest selected ancestor; force at simulated COM + reference COM moment. Powered tracking offsets gravity−buoyancy, not drag; limp uncompensated. Different mass/volume centres can torque at neutral buoyancy. Carrier loads reported, not solved; pull subtracts simulated-link fluid impulse. One-shots settle at first wrench; loops converge.

`fluid.reference` frozen, `fluid.candidate` measures rebuilt answer without feedback. `trackingBuoyancy` effective weight/centres; `appliedSelectedImpulseNs` actual impulse; `savedSkin` displacement. No dynamic drag on extra swing (editable damping approximation), CFD, measured lift or swim/fly controller. Ordinary previews incur no load-bake cost.
