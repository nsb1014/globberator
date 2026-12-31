# Loose skin

A spring patch follows body motion and orientation, using sampled collisions.

```json
"loose":{"belly":{"frame":{"station":"mid"},"mask":{"sphere":[0,-0.12,0]},
 "radius":0.05,"falloff":0.14,"freq":2.5,"damping":0.25}}
```

## Choose the area

The [mask](sculpting.md) fields `mask`, `frame`, `radius` and `protect` select skin. The mask must touch skin; only the largest connected patch is used. `falloff` fades along the skin, not through air. `host` names the bone unless implied by frame. `pair:true` mirrors the patch.

Rigid seated pieces move as a whole unless more than three voxels away or attached to their own bone. Sheets follow only where bones are shared.

## Set how it swings

- `freq` defaults to 3 swings per second. Lower frequency produces slower swings; weight and creature size do not select a frequency automatically. `damping` defaults to 0.3; 1 means no overshoot.
- `inertia` and `gravity` default to 1 (physical values). Gravity makes skin hang when the body turns; the rest pose already hangs. Scale matters.
- `max` defaults to half the falloff; at most 0.6 of falloff to prevent folding. The defaults are illustrative, not measured.

## Let a wave run through it

```json
"blubber":{"along":["pelvis","waist","chest"],"links":5,"mask":{"region":"body"},"freq":2,"damping":0.2}
```

`along` lists ordered bones instead of host. `links` defaults to 5 evenly spaced patches (range 2–12). `speed` defaults to the whole length in one swing, in recipe units per second. Excessive values are refused with a usable speed.

Mask skin beside every bone. `max` is at most 0.6 of patch spacing. Uniform motion makes patches move together, while a local jolt propagates. Slow waves make the patches more independent. The report lists blubber_1 and so on. A [held](holds.md) patch such as `bone:loose_blubber_3` stops the wave. Compression uses [pads](pads.md) or [soft](soft.md).

## Read the result

Clip `loose` rows report:
- `moves` and `time`: maximum movement and time.
- `atLimit`: share of the clip at maximum travel.
- `pushedOut`: share pushed back by other parts.
- `stillInside`: overlap exceeding allowed voxel and its time; a clear pose was not found within range.
- `held`: grip interval. `stillMoving`: a nonloop clip ended without settling.

The build reports affected parts; `protect` excludes them. Loops repeat. A one-shot starts at rest and settles. A hold on `bone:loose_NAME` stops the spring; `.translation` shifts the rest position with half skin weight and twice the travel.

## Ears and other hanging parts

Prims parts or limbs with explicit `chain` and `dynamics` swing bone by bone, including one-shots. `secondary.stillMovingDeg` reports end motion; `stillInside` reports residual overlap including combined bends and `maxDeg`. Names do not add springs.

Membranes and capes use bone tracks or rails; [motion swing](swing.md) bakes selected physics. There is no general cloth solver.

## Limits

Without `along`, the patch moves as one lump. Neither method folds the skin; a [shape](shapes.md) follows bends. The solver samples skin at each frame, allowing one voxel beyond the rest pose. Loose areas see clip shapes but swinging parts do not see clip shapes or scale. Loose patches do not push each other. The same part is not tested, so a dewlap can cross its chest.

## In the exported file

Ordinary baked bones `loose_NAME` or per-patch suffixes are present in every LOD. Runtime jiggle physics can drive them instead.
