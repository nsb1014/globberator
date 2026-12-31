# See where parts touch

Read-only contact, clipping and join-fold measurement on recipe/actual GLB: depth, time, skin locations, joint-turn estimates.

```sh
globberator motion touch RECIPE --clips walk
globberator motion touch GAME.glb --lod all
globberator motion touch GAME.glb --between hand_L,body --clips rest --out DIR --video
```

Recipe needs no export; `--lod all` measures every exported LOD; omitted `--clips` selects all clips. Broad scan covers overlapping and authored contact pairs; named pairs sample in more detail.

## Name the two sides

`globberator motion touch INPUT --list`: exact part names, groups (row members), bone:NAME and mirrored aliases JSON. GLB `--lod N|all`, `--recipe RECIPE` restores row names if needed. Rest skin only (recipe clay assembled), no clip bake/contact measurement; incompatible with measurement/output options.

- UID `body`, `hand_L`; unsuffixed paired part covers both.
- `bone:NAME` = dominant skin; e.g. `bone:hand_L,bone:thigh_L`.
- Combine with `+`: `fore_L+paw_L,body`; same name twice = self-fold.
- Repeat `--between hand_L,body --between hand_R,body` for multiple pairs.
- [Row](rows.md) UID groups pieces; single `scutes_3_L`.

Separate surfaces included per LOD. Foreign GLB without names uses bone-owned skin; multi-mesh must be LODs `NAME_LOD0`, `NAME_LOD1`…; join unrelated meshes first.

## Look at the skeleton first

`--out DIR`: skeleton, whole creature, paired regions around worst time, first part alone. `--video`: normal speed beside skeleton. Wrong pose → edit/optional [clear](clear.md); correct pose needing skin response → [soft](soft.md)/[mend](mend.md). Deep join folds not necessarily intended.

## Read the report

Metres; one row/pair/clip/LOD. Named rows worst violation first. Broad `reviewPriority`: new/worsened (`worsenedByM` > tolerance) and authored violations (actual `byM`) first, then existing/as-meant. Uncertain depth separate `estimates`, reason `worst.estimate`; named estimates remain `pairs`. Raw measurements, worst moments, coverage, `asMeant` unchanged. Broad prints first 12 measured pairs + full `reviewCounts`; `--out DIR` saves every measured row, estimate, unmeasured in `touch.json` (source for `--like`). Named/receipt-selected print all.

| Key | Meaning |
| --- | --- |
| `spans` | Contact intervals, deepest time/depth |
| `worst.state` | apart/touching/inside |
| `worst.depthM`, `gapM` | Deepest skin distance or gap, excluding proximity beside joins for gap |
| `worst.wrong`, `byM` | Intent difference, amount |
| `worst.places` | Now/rest, triangle, moving bones per part |
| `worst.joints` | Local displacement per degree, single-joint degrees to clear; omit >45° |
| `worst.shapes` | Active shapes, displacement toward other part |
| `worst.estimate` | Uncertainty reason |
| `atRestM` | Rest depth; edit part/intent, not clip |
| `worst.setInM` | Mounted seat depth; wrong only with authored intent |
| `seatFold` | Additional depth beside rest join (`seatM`), time/place; slight fold normal |

`seatFolds` ranks join-confined overlap; deep fused folds `unmeasured`. Mounted limits include full seat depth. Rest overlap allowed only mounts/[connections](rig-controls.md#declare-how-each-connection-must-hold); rebuild older GLBs lacking mount metadata.

`asMeant:null` = nothing measured wrong but intent unmeasured. Joint degrees linear, ignores limits, not repair. `lods[].coverage`: keys/midpoints/events, adaptive transition samples for named pairs; `ranOut` → narrow `--from`/`--to`. No intersample guarantee.

Broad native GLB: deep disconnected single-joint/no-morph overlaps may reuse 3 agreeing real samples (`rigidSamples`, `coverage.rigidPairs`), depth agreement ≤0.00001 m. Clear/uncertain/shared-seat/authored/named pairs fully sampled. Span describes constant relative geometry, not exact measurement every time; name pair for full sampling.

## Say what is meant

Any overlap wrong by default. Recipe [check](check.md) instead reviews newly buried skin at LOD0 keys + lower LOD0 peaks, same contact-depth/firm hold intent, not missing contact/clearance.

```json
"motion": {"touches": [
  {"between": ["hand", "body"], "as": "rest", "clips": ["idle"]},
  {"between": ["fore_L", "body"], "as": "press", "depth": 0.03, "start": 0.4, "end": 1.2, "clips": ["nap"]},
  {"between": ["tail", "hind"], "as": "clear", "gap": 0.02}
]}
```

| `as` | Wrong when |
| --- | --- |
| `clear` | Gap below `gap` (default 0) |
| `rest` | Apart or penetrates |
| `press` | Apart or deeper than `depth` |

Depth/gap recipe units; times seconds. Last matching row wins; omitted clips all. Mounted includes seat. Firm [skin hold](holds.md#hold-onto-skin) implicit rest; gap/point or clip base → unmeasured (check measures grip); row for whole-limb touch. GLB `--recipe RECIPE` reads intent. Rows change report/allowed [clear](clear.md) moves, not pose.

## Measure an edit

```sh
globberator motion touch EDITED.glb --like DIR/touch.json --out DIR2
```

Same pairs (incl estimates), clips, LODs; `comparison`:

| Key | Meaning |
| --- | --- |
| `before` | Earlier worst, distance from intent `byM` |
| `sameTime`, `changeM` | Same time now and byM change; negative better |
| `worstNow`, `worstChangeM` | New worst, may change time |
| `intentChanged`, `coverageChanged` | Not directly comparable |
| `samePlacesApartM` | Gap at same places; mesh change makes `samePlaces` stale |

## Limits

- `--seat M`: seat reach along skin, default join width. `--tolerance M`: touching threshold, default height/1000.
- One-sided web/fin has no inside: shorter way out estimated. Thin fins/wings can appear self-folded when bent; inspect.
- Broad detail scans may take minutes; named pairs often faster. Recipe clay finer/slower than game mesh; use `--clips`/larger `--voxel` for quick look, GLB final.
