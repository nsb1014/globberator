# Color, scales and short fur

Baked GLB material; no silhouette/pivot change. Layers apply in order.

```json
"material": {
  "coat": {"color": [0.55, 0.42, 0.28], "roughness": 0.9, "pattern": "fur", "size": 0.012, "length": 0.07},
  "belly": {"color": [0.85, 0.8, 0.7], "frame": {"station": "mid"},
            "mask": {"sphere": [0, -0.2, 0]}, "radius": 0.1, "falloff": 0.08},
  "horn": {"on": "horn", "pattern": "plain", "color": [0.45, 0.38, 0.28], "roughness": 0.45}
}
```

## What a layer does

| Field | Meaning/default |
| --- | --- |
| pattern | omitted=tint (retains pattern); plain=smooth; scales=rounded overlaps; fur=short tapered tufts; wrinkles=creases |
| color | RGB 0–1, inherits |
| roughness | 0 shiny–1 matte, inherits |
| aoStrength | 0 open–1 full baked AO, inherits (initial 1) |
| size | recipe-unit width, required for pattern |
| length | multiples of size (scales 1.2, fur 6, wrinkles 1) |
| depth | multiples of size (scales .2, fur .4, wrinkles .12) |
| vary | brightness variation, .15 (wrinkles .05) |
| flow | XYZ tip direction, nose→tail body / outward limbs/parts |
| strength | visibility fraction, 1 |
| patches | see [blotches](#blotches-damp-skin-and-streaks) |

## Where it goes

`on`: part/limb/body/list; unqualified both sides. `frame,mask,radius,falloff,protect,pair`: [sculpt masks](sculpting.md#frames-and-masks). Neither on nor mask → whole.

## Soften a dark AO patch

`{"on":"eye","aoStrength":0.25}`: AO-only layer; same blending. Omit inherits, 1 restores original, 0 white. Changes shared ORM red only, not occlusion casting/normal/geometry/live shadows. Native viewer's sun shadow isn't baked. Set AO 0 to diagnose remaining dark shadow/color/shape.

## Blotches, damp skin and streaks

```json
"material": {
  "hide": {"color": [0.45, 0.33, 0.27], "roughness": 0.85, "pattern": "wrinkles", "size": 0.05},
  "blotches": {"color": [0.6, 0.42, 0.36], "patches": {"size": 0.25, "share": 0.4}},
  "wet": {"roughness": 0.2, "color": [0.27, 0.19, 0.16], "strength": 0.8,
          "patches": {"size": 0.05, "length": 0.5, "share": 0.45, "edge": 0.2}}
}
```

`patches`: required size (recipe units), share .02–.98 (default .5), edge 0 hard–1 soft (.4), length (default size; larger streak), along XYZ (down), seed 0. Dark glossy appears wet, no running/drying. <3 voxels blurs.

## Look at it

```
globberator build RECIPE --no-anim --texture 2048 --out DIR
globberator render --glb DIR/NAME.glb --views side,three_quarter --out DIR/look
```

Recipe render/try/dense/Blender handoff plain clay. Report game.material: covers=touched fraction; shows=after falloff/strength; patchShare=fraction passed; texelsAcross=pattern width; check warns <4 (raise size or texture).

## Limits

No outline change: use [rows](rows.md) for silhouette details, Blender for long hair/freehand. Bumps deform with skin; markings mask-based.
