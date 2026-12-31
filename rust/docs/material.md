# Color, scales and short fur

Material is baked into the GLB without changing silhouette or pivots. Layers apply in order.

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

`on` names a part, limb, body or list; unqualified names cover both sides. `frame,mask,radius,falloff,protect,pair` use [sculpt masks](sculpting.md#frames-and-masks). With neither on nor mask, the layer covers the whole model.

## Soften a dark AO patch

`{"on":"eye","aoStrength":0.25}` is an AO-only layer with ordinary blending. Omission inherits the previous layer, 1 restores original AO, and 0 gives white. Only the shared ORM red channel changes, not occlusion casting, normals, geometry or live shadows. The native viewer's sun shadow is not baked. Set AO to 0 to distinguish remaining shadow, color or shape from baked AO.

## Blotches, damp skin and streaks

```json
"material": {
  "hide": {"color": [0.45, 0.33, 0.27], "roughness": 0.85, "pattern": "wrinkles", "size": 0.05},
  "blotches": {"color": [0.6, 0.42, 0.36], "patches": {"size": 0.25, "share": 0.4}},
  "wet": {"roughness": 0.2, "color": [0.27, 0.19, 0.16], "strength": 0.8,
          "patches": {"size": 0.05, "length": 0.5, "share": 0.45, "edge": 0.2}}
}
```

`patches` requires size in recipe units. Share ranges from 0.02 to 0.98 (default 0.5), edge from 0 hard to 1 soft (0.4), length defaults to size (larger makes a streak), along specifies XYZ direction (default down), and seed defaults to 0. Dark glossy patches appear wet but do not run or dry. Patches narrower than three voxels blur.

## Look at it

```
globberator build RECIPE --no-anim --texture 2048 --out DIR
globberator render --glb DIR/NAME.glb --views side,three_quarter --out DIR/look
```

Recipe render, try, dense builds and Blender handoff show plain clay. The game.material report gives covers (touched fraction), shows (after falloff and strength), patchShare (fraction passed) and texelsAcross (pattern width). Check warns below four texels across; raise size or texture resolution.

## Limits

Material does not change the outline. Use [rows](rows.md) for silhouette details and Blender for long hair or freehand markings. Bumps deform with the skin; markings use masks.
