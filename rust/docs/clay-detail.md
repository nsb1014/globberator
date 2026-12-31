# Give a face or a hand finer clay

`clay.voxel` base; `clay.detail` local subdivisions.

```json
"clay": {
  "voxel": 0.012,
  "detail": {
    "face": {"on": "head", "voxel": 0.003},
    "hands": {"on": ["hand", "thumb"], "voxel": 0.004}
  }
}
```

- `on`: part/limb/list; both sides unless _L/_R. Detail follows edited part, unlike fixed mask.
- `voxel`: ≥base/8; halve until ≤requested (0.012→0.003 for 0.004); report `finerClay`.
- `margin`: extra distance past part, default two cells.
- `mask` replaces on, supports radius/frame/pair ([sculpt](sculpting.md)); closed mesh, same field.

```json
  "eyes": {"mask": {"sphere": [0.08, 0.05, 0.1]}, "radius": 0.05, "frame": {"joint": "head"}, "pair": true, "voxel": 0.002}
  ```

## When to use it

`globberator try RECIPE --fine --views part:head`: full resolution; ordinary try doubles cells. Aim ≥3 cells across solid/gap; stair-stepped/broken features may be undersampled. Halved cells ≈4× triangles/8× memory locally; oversized memory/smoothing refused with size. Shared triangle budget: rough remainder → raise `--lods`.

## Keep an empty gap between flexing parts

Fused fingers/teeth/fins: fine cells cannot undo a bridge.

| Cause | Fix |
| --- | --- |
| intersecting solids | positive distal gap; intended overlap at root; fusion even at zero blend |
| shape blend | incoming [blend](forms.md#blend-shapes-without-a-ring) within part; for equal parallel radii, quadratic smooth union radius k closes gap g≤k/2; lower local blend, don't thin anatomy |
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

`rig resolve` gives join root names (fore_0_L); list mirrored joins separately. Unknown name error lists available roots. Explicit floors fixed across preview sizes; enclosing group still uses per-shape blends; omitted join default; `clayJoinFloors` reports effective floors. Detail doesn't change blend, diffusion or painted smoothing reach; [stretch](shapes.md) uses average whole-model cell.
