# Swing with real weight

Optional `motion swing` bakes secondary motion into editable corrections on an authored clip, using estimated solid mass proxies. Select flexible parts (a tail, ear or limp limb), or let the body hang from specified bones. The rest of the creature follows its authored motion; this isn't a gait or balance solver.

```sh
globberator motion swing RECIPE --clip walk --part tail --out DIR
globberator motion swing RECIPE --clip carried --part fore_L --limp --out DIR
globberator motion swing RECIPE --clip carried --part fore --limp --hits body,ground --out DIR
globberator motion swing RECIPE --clip hang --held hand_L --out DIR
```

`--part` takes a limb, chained part or bone; an unsided name selects both sides. Unselected descendants are treated as one rigid lump with their selected ancestor. Select independently animated descendants too.

## Use it, or a spring?

A recipe `dynamics` spring is a lightweight editable effect across clips. Swing is useful when scale, inertia or gravity matters (e.g. a heavy tail in a stop). Its correction replaces springs on selected bones for this clip. Set `scale.metersPerUnit` and review [mass](mass.md) estimates first.

## Set how it moves

| Option | Meaning |
| --- | --- |
| `--freq` | Tracking frequency in Hz; 2 by default, higher follows the authored pose more firmly. |
| `--damping` | Default 0.3; 0.1 oscillates, 1 settles without overshoot. |
| `--limp` | No powered tracking; hangs like a rope, with stabilized axial twist. |
| `--most` | Peak departure from authored pose in degrees; default 60, unlimited for limp parts, 60 for held-body mode. |

Frequency isn't a measured muscle property. A 1 m limp part swings roughly 0.6 Hz, 25 cm about 1.2 Hz and 4 m 0.3 Hz. For a part with some muscle, try two to four times that. Near clip frequency, swings can grow large. The tracking pose already carries its rest weight; acceleration, turns and tipping cause deviations. Respect explicit [joint ranges](skeleton.md); undeclared anatomical ranges default to zero, and an already out-of-range pose is not a license to extend it.

## Let the whole body hang or give way

`--held` replaces `--part`. It pins specified limb ends/bones to the authored pose **for the whole clip**. Author their trajectory and height first. `--freq 1` yields more than 2; `--limp` makes joints loose within their declared limits and `--most`.

- `--within 0.001` sets positional tolerance in metres (default 0.002 × creature size), with 1° angular tolerance. Actual saved clip is checked at frames and midpoints; higher fps can improve a between-key miss. `skinMovesM` reports skin movement near the pinned joint, not bone drift.
- The anchor can pull as well as push, but does not supply twisting torque; the body can hang down from a single grip. Held feet aren't ordinary unilateral floor contacts. `motion balance` with/without `--held` estimates these alternatives.
- A one-shot begins hanging settled, at anchor speed without rotation. Body translations appear as `moves` in the editable correction (recipe units, parent axes). No `--hits` or fluid combination.

## Let it land on something

Only named obstacles push back. `--hits body,ground` enables rigid proxies; accepts part names, both sides, `bone:NAME`, or comma-separated names. Include the swinging part itself (e.g. `--hits head,ear`) to enable its own/mirrored pieces' collisions.

| Option | Meaning |
| --- | --- |
| `--gap` | Contact clearance in metres, default 0. Negative permits intentional sink. |
| `--friction` | Dimensionless coefficient, default 0.5; 0 slides, 1 high grip. |

Rigid convex shapes approximate each bone's skin; obstacles neither deform nor move, and there is no restitution/bounce. Rest-overlapping proxies can remain that deep but not deepen. Read actual saved `hits.skin`, not just the shapes in `contact.png`.

| Field in `hits` | Meaning |
| --- | --- |
| `pushes` | Contact pair/time, maximum normal push `mostFrameN` (N averaged across frame, without friction). |
| `skin` | Actual deepest overlap before/after; `apartWhilePushedM` measures gap while proxies push; `itsOwn` denotes same-part pieces. |
| `met` | False if no hit. |
| `passThroughAsThin` / `passThroughAsJoined` / `passThroughAsBuried` | Proxy unavailable (thin/small), joined at rest or too deeply overlapping to determine separation. |

If the skin still overlaps, `next` may suggest a different gap. For all export LODs use `motion touch GLB --between A,B --lod all`. A crowded contact case is cut off around 20 s; select reachable obstacles.

## What throws it

Finished upstream poses (including existing springs/glides) and world path carry the selected links. Constant straight travel adds no acceleration, curved/drifting laps and one-shot starts/stops do. A one-shot already travelling was travelling before its start.

Loops must settle into repeatable motion. Raise damping or change frequency away from resonance; small `--most` caps can cause repeated striking and nonconvergence. Contact loops may require powered tracking or one-shot clips. Small residual closure may be corrected with `loop.settled:false` and `closedByDeg`; listed contact pushes are then from one lap, not steady periodic equilibrium.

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

The correction row in `motion.corrections` contains editable bone keys. Delete to undo; rerun after changes to motion, weights or shape. Same clip/parts replace the previous correction; `--id` names a different row.

## What it leaves out

- Unnamed obstacles aren't solved; `contact` only samples full skin at frames, ground only in ground intervals. [Touch](touch.md), [audit](motion-audit.md) and optional [clear](clear.md) (separate ID) diagnose/repair remaining overlaps.
- Ground support is not automatically preserved when naming a leg with `--part`. The kinematic carrier does not react to the swing. [Balance](balance.md) estimates loads separately.
- Soft contact requires separate [soft](soft.md) deformation. A rigid proxy doesn't predict tissue compression.
- A sliding or resizing selected joint is unsupported. Uncertain mass (open/crossing skin) requires corrected geometry or explicit `physics.parts` mass. Ordinary swing has gravity, no fluid drag.

## Optional water or air loads

A free-motion clip can have optional frozen one-way fluid forces on selected solid links:

```sh
globberator motion swing RECIPE --clip swim --part fin --medium water --in-place --velocity 0,0,1 --out DIR
globberator motion swing RECIPE --clip fly --part wing --medium air --in-place --flow 0,0,-3 --freq 3 --damping 0.7 --out DIR
```

See [fluid](fluid.md) for shared `--medium`, `--density`, `--normal`, `--tangent`, `--flow`, `--velocity`, `--in-place`, `--columns`, `--voxel` units and meanings (swing defaults to 240 columns for mass). The load bake refuses rotating world laps, grounded intervals, holds/plants/locks/balance-support motion, `--hits`, `--held`, uncertain closed volume/mass and animated scale.

Loads on finished unsprung reference skin map to the nearest selected ancestor once; world force acts at simulated COM plus the reference moment about link COM. Powered tracking offsets effective weight (gravity minus buoyancy), not drag. A limp link has no compensation; distinct mass and volume centres can produce torque even with neutral buoyancy. Carrier loads are reported, not solved; reported pull subtracts fluid impulse on simulated links. One-shot initialization holds the first wrench during settling; loops must converge.

`fluid.reference` is the frozen input; `fluid.candidate` freshly measures the rebuilt answer but does not feed back. `trackingBuoyancy` records effective weight/centres, `appliedSelectedImpulseNs` actual fluid impulse, `savedSkin` displacement. **Extra swing itself experiences no dynamic drag**; damping is an editable approximation. This isn't CFD, measured lift, or a swimming/flying controller. Ordinary previews do not incur these costs.
