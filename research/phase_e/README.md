# Phase E part verification

Verification record for part proportions, mounted poses and tip fits. Read when changing a part, joint, seat or anatomical target.

The library retains 328 active families. Each [part card](../../globberator/data/parts) gives its default proportion limits, the anatomical or functional basis for each limit, the reference views, and its mounting information. The [measurement record](proportions.json) reports the value checked for every target. Coordinates are part-local, with +X lateral on the authored side, +Y up and +Z forward.

| Check | Coverage and evidence |
| --- | --- |
| Default proportions | 382 measurements across all 328 families. Use the card's named landmarks and range to interpret a value. Whole-part width, height and length are the extents of the finished mesh along X, Y and Z. Oblique structures have principal-axis or anatomical section measurements where appropriate. A named extended-hand or mounted-tail reference uses the specified controls or host. [Measurements](proportions.json) |
| Limb poses and roots | 15 families, 29 mounted copies and four joint references per family. The check compares authored bend directions and ranges with the armature, inspects exposed skin across the midline, and measures the attachment to the torso. It also exercises the straight tarsal hinge through the animator on a rotated mount and its mirror. [Pose sheets and results](pose/README.md) |
| Interchangeable tips | 267 active family–tip combinations, plus 45 combinations involving retained legacy IDs. The fit check measures actual intersections at the seat, clearance farther up the shaft, abrupt cuff widening and orientation on a rotated host at rest and in two static bends. [Fit measurements, thresholds and views](fit/README.md) |
| Other authored mounts | The nasal pad stays seated on its own muzzle at both host scales and on each mirrored copy. The fringe reaches all 24 sampled sectors on both bell fixtures and the distal strands clear the bell. [Surface fit checks](../../tests/phase_e_surface.py) |
| Documentation | Each active family has a thumbnail, a neutral reference sheet and a part file. Socket hosts list their compatible active tips and tips list their hosts. Moving parts document their roles, reference poses and joint axes or hinge travel as applicable. [Recipe guide](../../docs/recipes-and-parts.md) |

## Interpreting the proportions

A specimen-derived band records the reference and its landmarks. For example, the bovine head uses temple breadth relative to the poll-to-muzzle chord, while a medusa fringe uses the individual strand's root radius relative to its curved free length. The revised bovine head measures 0.451 on the first ratio. The fringe measures 0.0214 on the second, has 80 exposed strands at default, and stays under the 20,000-triangle budget.

The sand-fringe digit now anchors its innermost scales to the toe. The [mesh qualification records](mesh-qualification.json) cover the bovine head, medusa fringe, sand-fringe digit and seahorse tail at default and control extremes, plus GLB reimport.

Many regional parts have an anatomical description but no published numerical range for the matching landmark. Their cards label functional design tolerances explicitly. These check properties such as whether a working face stays broad relative to its thickness, or a leading blade stays distinct from its root. A passing design check establishes compliance with that modeled shape. Species-specific calibration remains open wherever the card identifies it.

The [front, side and top sheets](views/01.jpg) preserve relative scale between the three views of one part. The two additional detail sheets expose undersides, rims and openings. In isolation, the dolphin gape is a thin streak and the two split-waterline eyes have subtle surface detail. Mounted views and sections from [Phase D](../phase_d/README.md) give context for host-dependent features. The static fit and pose samples establish results on the documented hosts and poses. Phase F covers motion.

## Reproduce

From the checkout root with Blender 4.3.2:

```sh
blender -b -t 2 --python-exit-code 1 -P tools/part_json.py -- --check
blender -b -t 2 --python-exit-code 1 -P tests/phase_e_proportions.py -- --out out/phase-e/proportions.json
blender -b -t 2 --python-exit-code 1 -P tests/phase_e_pose.py -- out/phase-e/poses
blender -b -t 2 --python-exit-code 1 -P tests/phase_e_fit.py -- --out out/phase-e/fit
blender -b -t 2 --python-exit-code 1 -P tools/audit_parts.py -- --size 150 --out out/phase-e/views
python3 tools/part_reference_sheets.py out/phase-e/views out/phase-e/sheets
blender -b -t 2 --python-exit-code 1 -P pf.py -- test
```
