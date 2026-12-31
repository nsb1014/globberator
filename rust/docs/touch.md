# See where parts touch

`globberator motion touch GAME.glb --between hand_L,body --clips rest --out DIR --video`. Read-only measurement on recipe clay or actual GLB. A broad scan includes overlapping and authored pairs; named pairs sample in more detail. `globberator help motion touch` gives arguments.

## Name the two sides

`--list` returns JSON of exact parts, groups (including row members), bone:NAME and mirrored aliases. For GLBs use `--lod N|all`, and `--recipe` for row names. Listing only reads rest skin (assembles recipe clay); no clip bake or measurement. It cannot combine with measurement or output options.

- An unsuffixed paired UID selects both sides. `bone:NAME` selects dominant skin.
- `+` joins parts (fore_L+paw_L,body). Repeat the same name for self-folds. Repeat `--between A,B` to name multiple pairs.
- A [row](rows.md) has its UID or a single piece such as scutes_3_L.
- All detail levels include separate surfaces. A foreign GLB without part names uses bone-owned skin. Multiple meshes must be detail levels named NAME_LOD0, NAME_LOD1 and so on; join unrelated meshes first.

## Look at the skeleton first

`--out` draws skeleton, whole creature, paired regions around the worst time and first part alone. `--video` shows normal-speed playback beside skeleton. Pose repair: [clear](clear.md); skin: [soft](soft.md) or [mend](mend.md).

## Read the report

Metres; one row per pair, clip and detail level. Broad `reviewPriority` puts new or worsened overlap (`worsenedByM` above tolerance) and authored violations (actual `byM`) first, then existing overlap and as-meant contact. Uncertain depths are in `estimates` with reason in `worst.estimate`. Named rows retain worst violation ordering, including estimates. Raw measurements, worst moments, coverage and asMeant remain unchanged.

Broad prints the first 12 measured pairs and `reviewCounts`. `--out` saves all measured, estimated and unmeasured rows in `touch.json`; `--like` reads the complete report. Named and receipt-selected pairs print all rows.

| Key | Meaning |
|---|---|
| `spans` | Contact intervals; deepest time and depth. |
| `worst.state` | apart, touching or inside. |
| `worst.depthM`, `gapM` | Depth or gap; gap excludes proximity beside joins. |
| `worst.wrong`, `byM` | Difference from intended contact. |
| `worst.places` | Posed and rest positions, triangle and moving bones. |
| `worst.joints` | Effect per degree and degrees to clear using one joint. More than 45 degrees omitted; linear estimate ignores limits. |
| `worst.shapes` | Active shapes and displacement toward other part. |
| `worst.estimate` | Reason for uncertainty. |
| `atRestM` | Rest depth; change shape or intent, not the clip. |
| `worst.setInM` | Mounted seat depth; wrong only under authored intent. |
| `seatFold` | Additional depth beside rest join (`seatM`), time and place. |

`seatFolds` ranks join-only overlap. Deep fused folds are unmeasured. Mounted limits include full seat depth. Rest overlap is allowed only at mounts or [connections](rig-controls.md#declare-how-each-connection-must-hold). Rebuild older GLBs missing mount data. `asMeant:null` means nothing measured wrong but intent remains unknown. Coverage includes keys, midpoints and events; named pairs add adaptive transition samples. `ranOut` means narrow `--from` and `--to`. No continuous guarantee.

A broad native scan may reuse three agreeing real samples for a deeply overlapping disconnected pair on the same joint with no morphs (`rigidSamples`, `coverage.rigidPairs`; depth difference at most 0.00001 metres). Clear, uncertain, shared/seat, authored and named pairs are fully sampled. Its span describes constant relative geometry, not measurement at every time. Name the pair for full sampling.

## Say what is meant

By default any overlap is wrong. [Check](check.md) measures only newly buried skin, not missing touch or gap.

```json
"motion":{"touches":[{"between":["hand","body"],"as":"rest","clips":["idle"]},{"between":["fore_L","body"],"as":"press","depth":0.03,"start":0.4,"end":1.2,"clips":["nap"]},{"between":["tail","hind"],"as":"clear","gap":0.02}]}
```

| Intent | Wrong when |
|---|---|
| `clear` | Gap below `gap` (default 0). |
| `rest` | Apart or inside. |
| `press` | Apart or deeper than `depth`. |

Depth and gap use recipe units; times use seconds. Last matching row wins; omitted clips means all. Mounted limits include the seat. A firm [skin hold](holds.md#hold-onto-skin) counts as rest. A gap, point or base clip is unmeasured (check measures grip); use a row for whole-limb touch. GLB `--recipe` loads intent. Rows change reporting and allowed [clear](clear.md) moves, not the pose.

## Measure an edit

`globberator motion touch EDITED.glb --like DIR/touch.json --out DIR2` repeats the same pairs (including estimates), clips and detail levels.

| `comparison` field | Meaning |
|---|---|
| `before` | Earlier worst and byM. |
| `sameTime`, `changeM` | Change at the same time (negative is better). |
| `worstNow`, `worstChangeM` | New worst, which may be at another time. |
| `intentChanged`, `coverageChanged` | Not directly comparable. |
| `samePlacesApartM` | Gap at same places; changed mesh makes `samePlaces` stale. |

## Limits

`--seat M` defaults to join width; `--tolerance M` to body height divided by 1000. Both use metres. A one-sided web or fin has no inside; the shortest exit is estimated. A thin bent sheet may appear folded. Broad detailed scans take minutes; named pairs are faster. Recipe clay is finer and slower; use `--clips` or a larger `--voxel` for a quick look, GLB for actual export.
