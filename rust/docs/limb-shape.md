# Shape a limb: haunches, shoulders and paddles

`sections` replaces the round bone profile with asymmetric flesh.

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

`at` is the joint index (0 first; -1 through 0 above the first joint on its bone axis). front, back, out and in are radial reaches in recipe units. Omitted values and positions beyond the sections use radii. Interpolation is smooth without overshoot; the right side is mirrored. Front points forward on a hanging limb and follows the shortest transported rotation on others. On a horizontal flipper, front is the leading edge and out is the top. On an overhead limb, out faces the body. Override with `sectionsFront:[0,0,1]`, also for a first bone pointing straight up. A final radius of zero ends at the voxel limit before the joint.

## Make it look alive

Negative sections cover the root and bind to the first bone. `rom RECIPE --joints hind_0_L --out DIR` shows both bend directions.

## Let a limb or a head flow into the body

For a stuck-on join, `mount.depth` moves the pivot (0 center, 1 surface). A superficial pivot protrudes. Sections above the pivot change only shape; `inset` seats parts. `rootBlend` fills the root crease (default 0.05 recipe units); parts use params.blend or shape blend. Excess blend swells forms and smooths details. [Surface modes](rig-controls.md): joined blends at the root, continuous throughout, independent and separate do not blend. A cave-in during motion suggests pivot or weight problems.

## Let the skin follow a deep swing

`skinSpread` widens the bend band with distance from the joint (default 0, maximum 1.5). Higher values reduce tears and foldover, tighten compressed skin and sink the limb. Use a scalar (e.g. skinSpread:0.7) or a list per successive joint [0.7,0.3]. It works without sections and keeps skin near the joint crisp. An independent root has no shared skin to spread. Joints and feet remain unchanged, with no borrowed limb bones. Overlapping spreads share skin. The report gives `skinSpread` for each joint; `settled:false` means the iteration limit was reached. Deep belly contact can crease; the pelvis or `girdle` can share the bend (`describe --part chain`).

## Keep the form of a bend with fewer triangles

```json
{"skin": {"rings": ["arm_0", "hind_1"]}}
```

`skin.rings` names the bone below the joint (hind_1 knee, fore_0 shoulder). An unqualified name selects both sides, and a limb UID selects all its joints. The maximum is 24 including mirrors. Rings share the LOD budget and may reduce rest detail elsewhere. They affect clay only, not kept meshes or plates. Rest geometry stays unchanged; a slight posed change can affect a soft-skin dent. They do not repair tears (use skinSpread or [mend](mend.md)). `skinRings` reports rings/count, apart/spacing, around/length; no blend yields zero and a reason in why. Levels are listed largest first: at is the skin weight fraction (0.5 midpoint), points and leftOut are counts. An empty list means no budget.

## Paddles and other forms

Small out/in values and a tapered back describe a thin paddle profile; other profiles use different reaches. Thin clay depends on [resolution](clay-detail.md). A [volume](volumes-and-membranes.md) adds anchored mass away from a bone; [sculpt](sculpting.md) edits the surface. A limb takes sections or shapes, not both.
