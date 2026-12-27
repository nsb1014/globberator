# Give a face or a hand finer clay

`clay.voxel` is the size of the clay's cells, and nothing much thinner than two of them
survives. A face, a hand or a foot often needs cells a quarter the size of the ones a back does.
Name the places that do, and leave the rest coarse:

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

The skin stays one closed surface, and the shapes, blends and sculpting inside the place don't
change. They are only cut finer.

## When to use it

1. Block out with coarse clay and no detail. It is quicker, and the big forms matter first.
2. When you start on eyelids, nostrils, lips, fingers or toes, name those parts here.
3. Look at them with `try --fine --views part:head`. Without `--fine`, every size is doubled.

Choose `voxel` so that the thinnest solid **or empty gap** you want to see is about three cells
wide. If the part is still broken or stair-stepped, it may be under-resolved.

## Keep an empty gap between flexing parts

Finer cells do not undo a clay bridge. If fingers, teeth, fins or other nearby forms have fused,
first check their authored geometry and blend, then sampling, then the reduced game mesh.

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
- **Reduction and motion:** inspect the dense clay and all exported detail levels (`lod review
  FILE.glb --out DIR`), then bend each intended moving bone in a clip to check the gap and
  joined root in motion. Raise a detail level's triangle allowance if it loses the gap.

These tools are optional. A deliberate web, overlapping volumes or a rigid surface can be
correct; only change what the brief calls for.

Halving a place's cells takes about four times the triangles there, and eight times the memory, so mark
the head and not the whole neck. A place that would take too much memory, or too long to smooth, is
refused before it is built, and the error says how much it asked for. In a game file the detail levels share one triangle budget: they
keep more triangles where the shape needs them. If the rest of the body comes out rough, raise `--lods`.

The skin bends the same in a finer place: `skin.diffusion` and painted smoothing reach as far as they do
in the rest. A [stretch](shapes.md) still blends by the average cell of the whole creature, so look at one
that crosses the edge of a finer place.
