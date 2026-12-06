# Review check sweep

Read when changing a review check in `globberator/review_checks.py`, or when triaging library findings.

The library and the stock rigs are generated, so neither is ground truth. A check is trusted because it catches planted defects (`test_review_checks` in `tests/suite.py`), not because stock assets pass it. A finding on a stock asset is a lead, not a verdict.

## Run

```sh
python3 tests/review_sweep.py OUT_DIR             # every stock rig and library part, about an hour
python3 tests/review_sweep.py OUT_DIR --parts ID   # selected parts
```

Each part is mounted at its default placement on a stock quadruped with its own parts removed. Limb-hosted parts go on the fore limb, tips replace the fore tip, and limb families are added as a flank limb. Core body plans are skipped. The run writes `findings.json` and `findings.md`.

Some findings come from the sweep's own setup, not the part: for example, a limb family added mid-flank on a quadruped may not reach the ground.

## Triage

Look at each flagged asset (`pf part`, `pf render`) and record it in the tables below:

- **defect**: the asset is wrong. Fix it through the research process; library part files are never edited by agents during a build.
- **setup**: an artifact of the sweep's mounting, not the part.
- **misfire**: the check is wrong. Narrow the check and add a planted-defect test that still catches the real flaw.

## Results

Full results: [findings.md](findings.md), from `python3 tests/review_sweep.py` on the checks as of the second run. The 4 skipped subjects are core body plans.

| Run | Clean | Flagged | Errors | Change |
| --- | --- | --- | --- | --- |
| First | 255 | 117 | 0 | Checks grouped islands by bone; `buried` under 25%. Mounting put tips and limb families where they did not fit (18 setup artifacts). |
| Second | 328 | 44 | 0 | Mounting fixed. Three misfires narrowed (below). A fourth, limb segments, was narrowed after this run: `wing_feathered` is clean on rerun. |

### Misfires narrowed

| Misfire | Evidence | Change | Test |
| --- | --- | --- | --- |
| Per-bone grouping | `interlocking_dorsal_spines`: the spines show plainly, but the root bone held only the bases, so `buried:P_x` read 0% visible | Group by part instance (root `P_` bone) and limb | `test_review_checks`: hidden-only part not also buried |
| Sealed roots | 889 of 1,606 sealed islands across the flagged parts touch a visible piece of the same part (tooth roots, spine bases) | `hidden` skips a sealed island joined to a visible piece of its own part or limb | Sealed sphere alone is hidden; joined to a protruding stick it is not |
| Limb segments | `wing_feathered`: the root segments sit in the body as designed, joined to the visible wing | Seating groups a limb's segments and tip as one subject (`subjects(rig, limbs=True)`) | `pf review` and the sweep pass `limbs=True` to `seating`; rerun of `wing_feathered` is clean |
| `buried` at 25% | Rendered tiles of the 10 to 25% band split about evenly: forcipules, tusks, scale armor and compound eyes read as designed with large embedded bases; fin_median, mussel lure and the basal disc are sunk. Below 10% nearly every part is invisible or a bare bump. Area weighting instead of vertex counts changed little. | Threshold 10% | Horns sunk to offset -0.3 (0.6% visible) are buried. At -0.2 (11%) they now pass. |

### Second-run findings

Each flagged part was compared with its rendered tile. Every finding matches what the tile shows; none is a misfire. The open question per part is the cause: the library's default mount (a defect, fixed through the research process) or the sweep's host, a stock quadruped's back, which suits few of these parts (setup).

| Finding | Parts | What the tiles show | Likely cause |
| --- | --- | --- | --- |
| `buried`, `hidden` (whole part) | byssal_tether_fan, chiton_pedal_sole, coiling_siphoning_proboscis, cubomedusan_tentacle_pedalium, ctenophore_comb_tracks, eversible_ventral_tube_pair, folding_fringe_swimming_oar, folding_rostral_sheath, hindfoot_excavation_spade, interlocking_caudal_rattle, latched_ventral_springfork, odonate_prehensile_labium, opposed_spined_foreleg, paired_cervical_display_sacs, paired_labellar_sponge, ray_fan_with_ventral_sword, sea_spider_ovigers, segmented_grasping_cirrus, serrated_primary_leading_edge, solid_axial_swim_paddle, stridulating_wing_feather_pair, stomatopod_hammer_limb, suction_disc_tarsal_palette | Invisible, a speck or a bare nub | Default mount sinks the part on this host. Many are ventral, limb or aquatic features placed on the back. |
| `buried` (mostly sunk) | asymmetric_shell_holdfast, fossorial_tibial_shovel, hooked_soft_abdominal_proleg, vertical_fang_chelicera | A dome or blob shows; the functional shape is under the skin | Default mount depth |
| `hidden` (sealed pieces) | imbricated_scale_armor, racked_baleen_plates, jaws_toothed, five_row_bossed_scutes, urchin_radial_spines, serial_caudal_finlets | The part shows; some pieces sit wholly inside the body or the part's own shell and join nothing visible | Library geometry (waste pieces) or placement depth |
| `detached` | brow_ridge, five_row_bossed_scutes, paired_to_single_caudal_scute_crest, serial_caudal_finlets, wing_feather, chiton_valved_dorsum, covert_train_elevation, urchin_radial_spines, expandable_trunk_envelope | Pieces float off the surface; visible gaps on brow_ridge, the scutes, the crest, the finlets and wing_feather | Default mount offset, or many-piece parts whose outer pieces do not touch |
| `detached` (mouth parts) | gular_palatal_seal, postincisor_oral_seal, jaws_toothed, rhinoceros_beetle_opposed_horns | Pieces hang below the stock quadruped's head, which has no jaw | Setup: the stock head has no mouth to seat them |
| `hidden` (limb) | tail_segmented | The whole chain lies inside the torso | Setup: a tail family mounted mid-flank |

`below_ground` was added after the second run, and the checks now run on the neutral standing pose that the review renders show, not the bind pose. On the bind pose `rig:clawed_hexapod`'s pincers sat 0.19 m under the floor, while the renders showed them clear; on the rendered pose every stock rig is clean. A full rerun on the rendered pose is pending.

Next: confirm each cause by mounting the part on a host it suits (`pf describe --part ID` for its host and hint), then fix defects through the research process.
