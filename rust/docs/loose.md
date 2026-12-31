# Loose skin

Spring patch driven by body motion/orientation, sampled collisions.

```json
"loose":{"belly":{"frame":{"station":"mid"},"mask":{"sphere":[0,-0.12,0]},
 "radius":0.05,"falloff":0.14,"freq":2.5,"damping":0.25}}
```

## Choose the area

[Mask](sculpting.md) `mask/frame/radius/protect`: must touch skin, largest connected patch. `falloff` fades along skin, not air; `host` bone if not implied by frame; `pair:true` mirrors. Rigid seated pieces ride whole except >3 voxels away/own bone; sheets only shared bones.

## Set how it swings

- `freq`=3 swings/s, heavy slower, small animals faster; `damping`=.3, 1=no overshoot.
- `inertia`=1, `gravity`=1 physical at 1; hangs when body turns (rest already hangs); scale matters.
- `max`=half falloff, ≤.6 falloff (else folds). Illustrative, not measured.

## Let a wave run through it

```json
"blubber":{"along":["pelvis","waist","chest"],"links":5,"mask":{"region":"body"},"freq":2,"damping":0.2}
```

`along` ordered bones replaces host; `links`=5 (2–12 even patches); `speed`=whole length/swing, recipe units/s, excessive refused with usable speed. Mask skin by every bone; max≤.6 patch spacing. Uniform motion together, local jolts propagate; slow waves independent. Report blubber_1 etc.; [held](holds.md) patch `bone:loose_blubber_3` stops wave. Compression: [pads](pads.md)/[soft](soft.md).

## Read the result

Clip `loose` rows: `moves/time` max/time; `atLimit` share at max, `pushedOut` share pushed back, `stillInside` overlap beyond allowed voxel/time (no clear pose in range), `held` interval, `stillMoving` nonloop unsettled. Build affected parts, `protect` excludes. Loops repeat; one-shot starts rest, settles. Hold `bone:loose_NAME` stops spring; `.translation` shifts rest (half skin weight, 2× travel).

## Ears and other hanging parts

Explicit `chain`/`dynamics` on prims part/limb: swings bone-by-bone even one-shots; `secondary.stillMovingDeg` end motion, `stillInside` residual overlap incl. combined bends/`maxDeg`. Names add no springs. Membrane/cape: bone tracks/rails; selected physics [motion swing](swing.md); no general cloth.

## Limits

Without along one lump; neither folds (bend-follow [shape](shapes.md)). Sample skin at every frame, one voxel beyond rest pose allowed; area sees clip shapes, swinging part not shapes/scale. Loose patches don't push each other; same part untested, dewlap can cross chest.

## In the exported file

Baked bones `loose_NAME`/suffix per patch every LOD; runtime jiggle may drive them.
