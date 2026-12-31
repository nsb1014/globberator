# Color, scales and short fur

`material` changes baked game-GLB color, roughness, AO and fine texture, not silhouette or joints.

```json
"material": {
  "coat": {"color": [0.55, 0.42, 0.28], "roughness": 0.9, "pattern": "fur", "size": 0.012, "length": 0.07},
  "belly": {"color": [0.85, 0.8, 0.7], "frame": {"station": "mid"},
            "mask": {"sphere": [0, -0.2, 0]}, "radius": 0.1, "falloff": 0.08},
  "horn": {"on": "horn", "pattern": "plain", "color": [0.45, 0.38, 0.28], "roughness": 0.45}
}
```

Layers apply in order; a tint retains the fur below, `plain` covers it.

## What a layer does

| `pattern` | Effect |
| --- | --- |
| left out | Changes color, roughness or AO strength, and keeps the pattern below |
| `plain` | Smooth, covering the pattern below |
| `scales` | Overlapping scales with rounded tips |
| `fur` | Short tapering tufts |
| `wrinkles` | Creased skin, as on an elephant. Some creases are deep and some hardly show |

| Field | Meaning | Default |
| --- | --- | --- |
| `color` | Red, green and blue from 0 to 1, as in an image editor | What is below |
| `roughness` | 0 is shiny, 1 is matte | What is below |
| `aoStrength` | 0 receives no baked ambient occlusion, 1 receives it fully | What is below (initially 1) |
| `size` | Width of one scale, tuft or plate of skin, in recipe units | Needed |
| `length` | Its length | 1.2 sizes for scales, 6 for fur, 1 for wrinkles |
| `depth` | How far it seems to stand out | 0.2 sizes, 0.4 for fur, 0.12 for wrinkles |
| `vary` | How much brightness differs from one to the next | 0.15, 0.05 for wrinkles |
| `flow` | The way tips point, `[x, y, z]` | From nose to tail on the body, outward on limbs and parts |
| `strength` | How much of the layer shows | 1 |
| `patches` | Breaks the layer up. See [below](#blotches-damp-skin-and-streaks) | |

## Where it goes

- `on` names a limb, a part or `body`, or a list of them. A name covers both sides of a pair.
- `frame`, `mask`, `radius`, `falloff` and `protect` work as in
  [sculpting](sculpting.md#frames-and-masks). `"pair": true` adds the mirrored mask.
- With neither, a layer covers everything.

## Soften a dark AO patch

If a dark patch on the exported skin is caused by baked ambient occlusion (AO),
add an AO-only layer, for example:

```json
"material": {
  "eyes": {"on": "eye", "aoStrength": 0.25}
}
```

AO follows ordinary layer masks, strength and ordering. Omission retains the layer below; 1 restores original AO, 0 fully opens it (values between lighten toward white).

Only the shared ORM red channel changes, not occlusion casting, normal map, geometry or real-time shadows. Globberator draws a sun shadow not in the file. Set `aoStrength:0` to distinguish baked AO from remaining shadow, color or shape.

## Blotches, damp skin and streaks

Use `patches` for irregular blotches or streaks, such as a painted wet-skin effect:

```json
"material": {
  "hide": {"color": [0.45, 0.33, 0.27], "roughness": 0.85, "pattern": "wrinkles", "size": 0.05},
  "blotches": {"color": [0.6, 0.42, 0.36], "patches": {"size": 0.25, "share": 0.4}},
  "wet": {"roughness": 0.2, "color": [0.27, 0.19, 0.16], "strength": 0.8,
          "patches": {"size": 0.05, "length": 0.5, "share": 0.45, "edge": 0.2}}
}
```

| Field | Meaning | Default |
| --- | --- | --- |
| `size` | About how wide a patch is, in recipe units | Needed |
| `share` | How much of the layer's own skin they cover, 0.02 to 0.98 | 0.5 |
| `edge` | 0 is a hard edge, 1 a very soft one | 0.4 |
| `length` | How far they are drawn out. More than `size` makes streaks | `size` |
| `along` | Which way they are drawn out, `[x, y, z]` | Down |
| `seed` | Picks another set | 0 |

- A dark glossy layer gives the appearance of wet skin. These patches are paint, not water that runs or dries in motion.
- A patch narrower than about three clay voxels blurs away.

## Look at it

The material exists only in the game file, so build it and render that file:

```
globberator build RECIPE --no-anim --texture 2048 --out DIR
globberator render --glb DIR/NAME.glb --views side,three_quarter --out DIR/look
```

`try`, recipe render, `--dense` and Blender handoff show plain clay.

The build report lists each layer under `game.material`. `covers` is how much of the skin it
touches at all, and `shows` how much of it you see once soft edges and `strength` count. With
patches, `patchShare` is how much of the layer they let through. `texelsAcross` is the width of one scale or tuft in the texture. `check` warns
below 4, where the pattern blurs away. Raise `size` or `--texture`.

## Limits

- Use [rows](rows.md) for silhouette-defining scales/plates and Blender for long hair.
- The bumps bend and stretch with the skin.
- Markings come from masks. Paint freehand ones in Blender.
