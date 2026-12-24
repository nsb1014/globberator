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

Choose `voxel` so that the thinnest thing you want to see is about three cells thick. If the part is
still broken or stair-stepped, it is thinner than that.

Halving a place's cells takes about four times the triangles there, and eight times the memory, so mark
the head and not the whole neck. A place that would take too much memory, or too long to smooth, is
refused before it is built, and the error says how much it asked for. In a game file the detail levels share one triangle budget: they
keep more triangles where the shape needs them. If the rest of the body comes out rough, raise `--lods`.

The skin bends the same in a finer place: `skin.diffusion` and painted smoothing reach as far as they do
in the rest. A [stretch](shapes.md) still blends by the average cell of the whole creature, so look at one
that crosses the edge of a finer place.
