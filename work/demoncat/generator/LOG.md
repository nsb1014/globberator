# Demon cat, generator-only build

- 2026-12-19T13:55:55Z START. Read AGENTS.md, BRIEF.md, ref ratios, allowed_generators.json. Created r00.json from the quadruped template (all generators: spine_body, chain limbs, paw_digitigrade, blob).
- 2026-12-19T14:00:48Z candidate 000 (r05): blockout. Iterated r01-r05 by renders: ears were edge-on (loft 'across' axis wrong) -> across [0,1,0.25]; trunk too deep/legs too short (weasel/dachshund read) -> trunk h 0.15-0.17, trunk shortened to ~0.95, legs lengthened; head looked small from the side -> scaled the whole head assembly 1.1. Re-initialised the run (anatomy checks must be in the run's first recipe).
- 2026-12-19T14:06:27Z candidate 001 (r10) REJECTED: interocular check failed because a prims chain bone on the eye is re-pivoted ~0.017 outward (bone != visual eye centre). Fix: eyeball back to a blob with bone:true (bone exactly at centre), lids as chainless prims. Also: feed authored (crouch/body_pitch/head_pitch + bone:neck1/bone:head keys); first try over-rotated the head (horns pointing forward, ~100 deg) -> reduced neck1 30, head_pitch 18. All 5 gates passed on r10.
- 2026-12-19T14:13:08Z candidate 002 (r13): eye fix verified (interocular 0.228 exact), ears tilted up, feed neck bend split over neck1+neck2 with neck weight smoothing (chest stretch 3.46x->2.5x). Superseded by 003, left unreviewed-final.
- 2026-12-19T14:13:08Z candidate 003 (r16) ACCEPTED: ears angled forward and cupped with a subtract ellipsoid (prims 'subtract' works cleanly on a thin loft, no holes), broader ear blade, stockier forelegs, smaller muzzle; skin smooth strokes on hind_upper/fore_upper removed per-clip pelvis compression and leg rom folds. 5/5 gates.
- 2026-12-19T14:25:26Z candidate 004 (r20): re-measured the GLB with tools/measure.py (orthographic projection of bind-pose mesh along review camera dirs, landmarks by dominant skin bone). Front: eye-nose 0.43 and crown-chin 1.97 were short -> lowered nose/muzzle/chin, added crown fluff blob; ear span 4.26 -> moved ear bases in and tilted up (4.08); forepaw width 0.94 io -> paw size 1.6 (1.08). Tail reshaped as a lower J curve (0.152 segments) - tail z-span/withers check dropped to 1.35 (fail) with 0.142 segments, fixed by lengthening. Lower chin caused 'head into chest' collision (9% height) in feed -> more crouch/body_pitch, less neck flex, neck1 translated 0.025 forward.
- 2026-12-19T14:25:26Z candidate 005 (r21): thicker horns (taper exp 0.72) with deeper ridges, trunk girth +0.015.
- 2026-12-19T14:25:26Z candidate 006 (r24): run restyled from stock run (stride 1.45, lift 1.3, bob 1.3) - stock run was a short-legged shuffle (motionFit: legs 18% of body length). Tail spring dynamics {freq 5, damping 0.7} made the tail snap vertical -> reverted to default springs.
- 2026-12-19T14:25:26Z candidate 007 (r25) ACCEPTED: horn ridges ramped in from 10-22% of length (crumpled rings at the root gone), flatter muzzle. 5/5 gates. Ears/horns are rigid (bones parented to head, all shapes on bone 0); no clip drives them, so no separate rig pose study; tail_0 rom bend- -60 fold 13% is outside clip range.
- 2026-12-19T14:27:40Z FINISH: run finish passed (5/5 gates, anatomy pass), 8/8 clips exported. Allowed-ids check passed (tools/allowed_check.py -> allowed_check.json: spine_body, chain, paw_digitigrade, blob, prims only; 27 part/generator keys scanned, 0 violations). Final ratios in measure_final.json.

## Generators per feature
- Trunk: spine_body (9 stations). Legs: chain (3 segments) + paw_digitigrade tips (fore size 1.6, hind 1.2). Tail: chain (8 segments) + 9 prims cone spikes mounted onLimb tail.
- Head: blob cranium + blob cheek ruff pair + prims cone tufts + blob muzzle/whisker pads/chin/nose/brow/crown fluff + blob eyeballs (bone:true) + chainless prims lids. Chest fluff: blob on spine.
- Horns: prims loft (catmull-rom lyre centreline, 37 rings, ridges as ring-radius ripple), 2-joint chain, all on bone 0.
- Ears: prims loft (flat triangular blade) + subtract ellipsoid cup, 2-joint chain, rigid.
- What I'd have wanted from a library part: a feline head with real eye sockets, brow and W-shaped muzzle (blobs read puppy-like); a cat paw with retractile claws and separated toe beans; a ridged horn generator with a root collar; an ear with a fur tuft/inner fur; a tail with a native dorsal spike row that follows the tail curve and bends with it (each spike here is rigid to one tail segment).

## Problems and fixes (summary)
- prims chain bones get re-pivoted (eye bone moved 0.017 outward), so landmarks should be blob bone:true.
- loft 'across' axis decides which way a flat ear faces; first try was edge-on.
- Anatomy checks are pinned at run init: had to re-init the run once.
- Head into chest collision in feed after lengthening the face; dorsal withers stretch in feed (2.9x thin strip) left as a warning.
- Stiffer tail spring dynamics made the tail snap vertical; default kept.
