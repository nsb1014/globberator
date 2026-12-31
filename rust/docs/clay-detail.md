# Give a face or a hand finer clay

`clay.detail` refines locally; `clay.voxel` is the base cell size:

```json
"clay": {
  "voxel": 0.012,
  "detail": {
    "face": {"on": "head", "voxel": 0.003},
    "hands": {"on": ["hand", "thumb"], "voxel": 0.004}
  }
}
```

- **`on`** is a limb or part, or a list of them. It takes both sides unless the name ends in
  `_L` or `_R`.
- **`voxel`** can be down to an eighth of `clay.voxel`. The cell is halved until it is at least this
  small, so 0.012 with 0.004 gives 0.003. The build report's `finerClay` says what was used.
- A part's place goes with its clay: pull a snout out with a grab, and it is fine to its new tip.
  A `mask` stays where you put it.
- **`margin`** is how far the finer clay goes on past the part, two cells by default.
- To mark only a piece of a part, such as an eye, give a `mask` in place of `on`, with `radius`,
  `frame` and `pair` as in [sculpting](sculpting.md):

  ```json
  "eyes": {"mask": {"sphere": [0.08, 0.05, 0.1]}, "radius": 0.05, "frame": {"joint": "head"}, "pair": true, "voxel": 0.002}
  ```

The skin stays closed; detail samples the same shapes, blends and sculpted field.

## When to use it

`globberator try RECIPE --fine --views part:head` previews full resolution; otherwise try doubles every cell size.
Aim for about three cells across the thinnest solid **or gap**. Broken or stair-stepped features may be under-resolved.

## Keep an empty gap between flexing parts

Fused fingers, teeth or fins? Finer cells do not undo a clay bridge.

- **Geometry:** two overlapping solids fuse even with zero blend and arbitrarily fine cells.
  Keep the intended overlap at the root, but leave a real positive gap farther out.
- **Shape blend:** within a `prims` group, each shape's `blend` smooths it into the preceding
  shapes; if two parallel equal-radius solids have gap `g`, a quadratic smooth union of radius
  `k` fills the midpoint when `g <= k/2`. Set a small or zero per-shape `blend` on the forms
  that need separation, and keep the intended root web as overlapping geometry. Do not thin
  the entire form just to make a gap.
- **Distal join fillet:** separately joined appendages have a root blend that fades to a fillet
  of two base voxels (capped by the root blend). Local detail samples that same field. If the
  fillet closes a real gap, opt in to a smaller physical fillet on the specific resolved join
  root bones, without reducing the root blend:

  ```json
  "clay": {
    "voxel": 0.016,
    "detail": {"tips": {"on": ["branchA", "branchB"], "voxel": 0.002}},
    "joinFloor": {"branchA": 0.004, "branchB": 0.004}
  }
  ```

  `joinFloor` is a map from exact resolved clay join root bone names to nonnegative distances
  in recipe units; use 0 for a hard distal union. The root radius and reach are unchanged.
  Use exact names from `rig resolve` (e.g. `fore_0_L`) and explicitly list both mirrored joins
  when wanted; an unknown name is an error with the available join roots. The explicit radius
  stays fixed when the preview changes cell size. Parts within the
  same enclosing appendage group still use their own shape blends. An omitted join keeps
  the default. The build report lists the effective floors in `clayJoinFloors`.
- **Sampling:** after the field has a gap, use local `clay.detail` fine enough to resolve it
  and preview with `--fine`. A gap smaller than a few cells may disappear depending on the
  grid alignment. Detail does not change root or shape blend.
- **Reduction:** lost gaps in exported detail levels (`lod review FILE.glb --out DIR`) may need more triangles.

Halving local cells costs about 4× triangles and 8× memory. Oversized memory/smoothing work is refused with requested size. Detail shares the LOD triangle budget; raise `--lods` if the rest becomes rough.

Detail does not change `skin.diffusion` or painted smoothing reach. [Stretch](shapes.md) blends by the creature's average cell size.
