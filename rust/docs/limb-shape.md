# Shape a limb: haunches, shoulders and paddles

`sections` replaces round bone profile with asymmetric flesh.

```json
{"uid": "hind", "generator": "chain", "role": "leg",
 "mount": {"bind": ["r0", "r1", 0.15], "theta": -25, "depth": 0.75},
 "segments": [[0.09, -0.2, 0.1], [0, -0.24, -0.1], [0, -0.13, 0.05]],
 "radii": [0.09, 0.075, 0.05, 0.04],
 "sections": [
   {"at": -0.45, "front": 0.11, "back": 0.13, "out": 0.07},
   {"at": 0.2, "front": 0.13, "back": 0.17, "out": 0.075},
   {"at": 0.75, "front": 0.08, "back": 0.12, "out": 0.06},
   {"at": 1, "front": 0.065, "back": 0.06, "out": 0.05, "in": 0.05}]}
```

`at`: joint index (0 first; -1..0 above first on bone axis). front/back/out/in: recipe-unit radial reach; omitted/beyond sections use radii. Smooth interpolation without overshoot; right mirrored. Front = forward on hanging limb, shortest rotation transported along others (horizontal flipper front=leading, out=top; overhead out faces body). Override `sectionsFront:[0,0,1]` (also straight-up first bone). Last radius 0 ends at voxel limit before joint.

## Make it look alive

Negative sections cover root, bind first bone. `rom RECIPE --joints hind_0_L --out DIR` shows both bend directions.

## Let a limb or a head flow into the body

Stuck-on join: `mount.depth` moves pivot (0 center, 1 surface); superficial pivot protrudes. Sections above pivot shape only; `inset` seats parts. `rootBlend` fills root crease (default .05 recipe units); parts use params.blend/shape blend. Excess blend swells/smooths details. [Surface modes](rig-controls.md): joined root, continuous whole, independent/separate no blend. Cave-in during motion: pivot/weights.

## Let the skin follow a deep swing

`skinSpread` widens bend band by distance to joint; default 0, max 1.5. Higher reduces tears/foldover, tightens compressed skin and sinks limb. Scalar (e.g. skinSpread:0.7) or list per successive joint [0.7,0.3]; works without sections, near-joint skin stays crisp. Independent root has no shared skin to spread. Joints/feet unchanged, no borrowed limb bones; overlapping spreads share skin. Report `skinSpread` per joint, `settled:false` iteration limit. Deep belly contact can crease; pelvis/`girdle` shares bend (`describe --part chain`).

## Keep the form of a bend with fewer triangles

```json
{"skin": {"rings": ["arm_0", "hind_1"]}}
```

`skin.rings`: bone below joint (hind_1 knee, fore_0 shoulder), unqualified both sides, limb UID all joints. Max 24 incl mirrors; shared LOD budget, may reduce rest detail elsewhere. Clay only; not kept mesh/plates. Rest unchanged, slight posed change can affect soft-skin dent. Doesn't fix tear (skinSpread/[mend](mend.md)). `skinRings`: rings/count, apart/spacing, around/length; no blend → 0/why. levels largest first: at=skin weight fraction (0.5 mid), points, leftOut; empty=no budget.

## Paddles and other forms

Small out/in, taper back for paddle. Thin features see [clay detail](clay-detail.md). Off-bone mass: [volume](volumes-and-membranes.md)/[sculpt](sculpting.md); sections xor shapes.
