# Give a face or a hand finer clay

`clay.voxel` is the base cell size. `clay.detail` subdivides local regions.

```json
"clay": {
  "voxel": 0.012,
  "detail": {
    "face": {"on": "head", "voxel": 0.003},
    "hands": {"on": ["hand", "thumb"], "voxel": 0.004}
  }
}
```

- `on` names a part, limb or list, covering both sides unless the name ends in `_L` or `_R`. Detail follows an edited part; a fixed mask does not.
- `voxel` cannot be smaller than the base cell divided by eight. Cells halve until they are at most the requested size (0.012 becomes 0.003 for a request of 0.004). The report gives `finerClay`.
- `margin` is extra distance beyond the part, default two cells.
- `mask` replaces `on` and supports radius, frame and pair ([sculpt](sculpting.md)). The mesh remains closed and samples the same field.

```json
  "eyes": {"mask": {"sphere": [0.08, 0.05, 0.1]}, "radius": 0.05, "frame": {"joint": "head"}, "pair": true, "voxel": 0.002}
```

## When to use it

`globberator try RECIPE --fine --views part:head` previews full resolution; ordinary try doubles cell sizes. A solid or gap spanning at least three cells is less sensitive to sampling alignment; stair-stepped or broken features may be undersampled. Halving cells costs about four times the triangles and eight times the memory locally. Excessive memory or smoothing work is refused with the requested size. Detail shares the triangle budget; higher `--lods` allowances can retain more triangles at higher export cost.

## Keep an empty gap between flexing parts

Fused fingers/teeth/fins: fine cells cannot undo a bridge.

| Cause | Fix |
| --- | --- |
| intersecting solids | positive distal gap; intended overlap at root; fusion even at zero blend |
| shape blend | incoming [blend](forms.md#blend-shapes-without-a-ring) within part; for equal parallel radii, quadratic smooth union radius k closes gap g≤k/2; a smaller local blend can retain a gap without thinning the authored shapes |
| distal join fillet | root blend fades to 2 base voxels (capped by root blend); local detail samples same field. Override `joinFloor` on exact resolved root bones, recipe units ≥0, 0 hard distal union; root radius/reach unchanged |
| sampling | positive field gap needs several cells; grid alignment can erase narrow gaps |
| LOD | lost gap → higher triangle allowance; `lod review FILE.glb --out DIR` |

```json
  "clay": {
    "voxel": 0.016,
    "detail": {"tips": {"on": ["branchA", "branchB"], "voxel": 0.002}},
    "joinFloor": {"branchA": 0.004, "branchB": 0.004}
  }
```

`rig resolve` gives join root names (for example, fore_0_L). List mirrored joins separately. Unknown names produce an error listing available roots. Explicit floors remain fixed across preview sizes. Enclosing groups still use per-shape blends; omitted joins keep the default. `clayJoinFloors` reports effective floors. Detail does not change blend, diffusion or painted smoothing reach. [Stretch](shapes.md) uses the average cell size of the whole model.
