# See where parts touch

`globberator motion touch GAME.glb --between hand_L,body --clips rest --out DIR --video`. Read-only recipe clay or GLB, broad overlap+authored pairs, named denser. `globberator help motion touch` args.

## Name the two sides

--list JSON exact parts/groups incl row members, bone:NAME and mirrored aliases; GLB --lod N|all, --recipe row names. Rest skin only (recipe clay assembled), no clip bake/measurement; incompatible measurement/output options. UID unsuffixed paired both; bone:NAME dominant skin; + joins (fore_L+paw_L,body), same name twice self-fold, repeat --between A,B for pairs. [Row](rows.md) UID or scutes_3_L single piece. Separate surfaces all LODs; foreign no names bone-owned; multi-mesh must NAME_LOD0, NAME_LOD1… (join unrelated meshes).

## Look at the skeleton first

--out skeleton/whole/paired worst-time/first part alone, --video normal speed beside skeleton. Pose [clear](clear.md), skin [soft](soft.md)/[mend](mend.md).

## Read the report

Metres, row/pair/clip/LOD. Broad reviewPriority: new/worsened (worsenedByM>tolerance) + authored actual byM first, then existing/as-meant; uncertain estimates separate with worst.estimate reason. Named rows worst violation first incl estimates. Raw measurements/worst/coverage/asMeant unchanged. Broad prints first 12 measured pairs + reviewCounts; --out touch.json full measured/estimates/unmeasured, --like reads complete; named/receipt-selected all printed.

| Key | Meaning |
|---|---|
| spans | Contact intervals, deepest time/depth |
| worst.state | apart/touching/inside |
| worst.depthM/gapM | Depth/gap excluding join proximity for gap |
| worst.wrong/byM | Deviation from intent |
| worst.places | Posed/rest, triangle, moving bones |
| worst.joints | Per-degree effect, single-joint degrees to clear; >45° omitted, linear ignores limits |
| worst.shapes | Active shapes, displacement toward other |
| worst.estimate | Uncertainty why |
| atRestM | Rest depth (shape/intent, not clip) |
| worst.setInM | Mounted seat depth wrong only with authored intent |
| seatFold | Extra depth beside rest join seatM, time/place |

seatFolds ranks confined joins; fused deep folds unmeasured. Mounted limits full seat depth. Rest overlap allowed mounts/[connections](rig-controls.md#declare-how-each-connection-must-hold); rebuild old missing mount data. asMeant:null no measured wrong but unknown intent. Coverage keys/midpoints/events, named adaptive transitions; ranOut narrow --from/--to; not continuous.

Broad native: deep disconnected same-joint/no-morph pair may reuse 3 agreeing real samples (rigidSamples/coverage.rigidPairs; ≤0.00001m depth difference); clear/uncertain/shared-seat/authored/named fully sampled. Span constant relative geometry, not each time measured; name for full.

## Say what is meant

Default any overlap wrong; [check](check.md) newly buried only, not missing touch/gap.

```json
"motion":{"touches":[{"between":["hand","body"],"as":"rest","clips":["idle"]},{"between":["fore_L","body"],"as":"press","depth":0.03,"start":0.4,"end":1.2,"clips":["nap"]},{"between":["tail","hind"],"as":"clear","gap":0.02}]}
```

Wrong: clear gap below gap (default0); rest apart/inside; press apart/deeper than depth. Recipe units, seconds; last match wins; omitted clips all. Firm [skin hold](holds.md#hold-onto-skin) implicit rest, gap/point/base clip unmeasured (check grip); row for whole limb. GLB --recipe loads intent; rows don't move pose, constrain reporting/[clear](clear.md).

## Measure an edit

`globberator motion touch EDITED.glb --like DIR/touch.json --out DIR2`: same pairs incl estimates/clips/LODs. comparison before worst/byM; sameTime/changeM (negative better); worstNow/worstChangeM may shift time; intentChanged/coverageChanged not comparable; samePlacesApartM gap, changed mesh samePlaces stale.

## Limits

--seat M default join width; --tolerance M default height/1000. One-sided web/fin no inside, shortest exit estimated; thin bent sheet apparent fold. Broad detailed minutes, named faster; clay finer/slower, --clips/larger --voxel quick, GLB actual export.
