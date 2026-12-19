# Demon cat, LIBRARY build log

- 2026-12-19T13:55:22Z START. Read AGENTS.md, BRIEF.md, reference.png, ref_ratios.json.
- 2026-12-19T14:10:35Z candidates 000 (blockout+features) and 001 (head x1.15, lyre horns, re-seated eyes, voxel .006) recorded rig-only.

## Candidates
- 000 (2026-12-19T14:06:11Z, rig-only): blockout + fitted features. spine_body trunk, blob head/ruff/snout/chin, stock eye_camera, nose_pad, bilateral_mystacial_pads, ear_pinna, horn_sweep, paw_padded, 8x horn_sweep tail spikes. Why: first full assembly to compare against reference.
- 001 (2026-12-19T14:10:27Z, rig-only): head assembly x1.15 (head too small: trunk/HW 2.71 -> 2.28), horns thicker + wider-set with hook (lyre U), ears broader/lower/forward, eyes re-seated (lid rims merged into goggles), bulkier trunk, stockier legs, chest bib, larger spikes, voxel 0.006.
- 002 (2026-12-19T14:14:31Z): motion added. Library studies standing->idle, walk, trot->run baked (native bindings), native hop/landing/startle/scan, feed authored with direct bone tracks. All 5 gates pass. Feed lowered head into fore_upper_L (6% deep at 1.2 s).
- 003 (2026-12-19T14:17:46Z): feed reshaped (less neck1 bend, more neck2/head pitch, neck1 forward translation 0.04) so muzzle reaches the ground in front of the forepaws with no collision. ACCEPTED 2026-12-19T14:18:29Z.

## Problems and fixes
- Whole-mesh ground gate failed by 3.2 cm in every clip: catalog paw_padded under legacy chain-terminal contact sampling sank below the sole. Fix: tip.contactMode "tipMesh" on both paw pairs.
- ear_pinna is "native"-oriented (stands upright whatever the mount normal); rot [0,0,-50] flares it out near horizontal. Default size gave 0.56-unit ears; size param needed ~0.9 (after head scale 1.04).
- horn_sweep: sweep alone curls the tip outward; the lyre shape needed rot [0,-90,0] so the hook curls inward, plus an outward/back-tilted mount normal [1.2,1,-0.6]. Length is controlled by size, not the length param alone (length .30 gave a 0.63 chord).
- eye_camera: at inset .45 bulge .35 the almond lid rims of both eyes merged into a goggle ring; at inset .9 eyes read closed. inset .7, bulge .8, size 1.0 (after scale) and voxel 0.006 gave distinct round eyes. The lids still read cartoonish.
- Eye bones own most of the face skin (eye-dominant vertices span x 0.002-0.095): harmless because eyes never animate, but flagged as restFusion head/eye.
- Changing trunk depth rescales the whole creature (scale is by withers), so head ratios have to be rechecked after body edits.
- Shoulder skin stretch 2.6x in walk/run (fore_upper_L): tried skin.diffusion on fore_upper (moved the stretch to fore_lower, 2.9x) and rootReach 0.6 (no change). Left as an unresolved warning.
- Feed neck1 local stretch 4.4x over ~159 triangles at 2.03 s (neck translation). Unresolved warning.

## Stock parts used
- eye_camera (pair): large forward eye with globe; fit after inset/bulge tuning.
- nose_pad: small cat nose on the snout blob.
- bilateral_mystacial_pads: cat whisker pads, gives the short kitten muzzle.
- ear_pinna (pair): big triangular ears, flared with rot.
- horn_sweep (pair): lyre horns via hook + rot; no ridges available (brief asks for ridged horns).
- horn_sweep x8 on the tail chain (onLimb tail, at 0.36-0.92, rot -60 deg): single dorsal row of backward spikes, each skinned to its local tail segment.
- paw_padded (fore 1.12, hind 0.9, tipMesh contact): broad paws with visible toes.
- Considered and rejected: crest_dorsal (one rigid piece, would not follow a bending tail), spiny_tail_whorls (rings all around, not a dorsal row), head_bovine, muzzle (dog-like), whiskers (thin strands), mane, radial_acoustic_face_disc.
## Generators used (fallback)
- spine_body trunk with 9 stations; chain limbs (fore, hind, tail); blob head, cheek ruff, snout, chin, chest bib. No stock cat head/cranium exists in the catalog.
- 2026-12-19T14:23:01Z FINISH: run finish passed all 5 gates; review.mp4, contact sheet, GLB in run/final. results.json written. Re-measured on final GLB and on front/three_quarter renders (final_measure/).
