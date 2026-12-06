# Phase D part review

Historical family review and retention decisions. Read when adding a family that may overlap an existing one.

All 30 families assigned to Phase D remain active. Twelve received geometry corrections and eighteen passed their fixture checks with the existing geometry. The review evaluated each outstanding Phase A question on the finished mesh, using neutral mounts, section views or control limits as the feature required. The per-family `phase_d` entry in the [audit records](../part_records.json) gives the current decision, supporting evidence, qualification result and limits. The surrounding Phase A entry preserves the finding that prompted the review.

| Review | Families | Examples of evidence |
| --- | ---: | --- |
| [Feeding structures](oral/README.md) | 7 | Groove pitch and depth, ridge exposure, sieve outlets and placement on the bell or jaw |
| [Head and body surfaces](sensory/README.md) | 8 | Crown-to-head ratios, aperture coverage, facial sensor seats, pit and pouch sections |
| [Appendages and fins](appendages/README.md) | 8 | Holdfast rasp contact, foot clearance, cup spacing, foreflipper stroke and median-fin fit |
| [Wing and locking structures](wings/README.md) | 7 | Spine engagement and release, scraper clearance, static membrane anchors and thorax fit |

The [catalog comparison](comparisons/README.md) covers the 328 active families, including the six tips introduced in Phase B. Each family now names its nearest alternatives and explains when to use it. The palette and CLI share five categories. Use `pf.py search --category locomotion --function swim` to narrow a category by the part's physical job. Existing recipes keep their part IDs, placement sockets and symmetry.

## Verification

Blender 4.3.2 built 215 default and control-bound cases for the 30 reviewed parts. Each passed finite-vertex, manifold-edge, triangle-area, component-volume and 20,000-triangle checks. The largest case had 18,768 triangles. Every default rebuilt deterministically, passed GLB reimport and rendered from eight directions. The fixture sheets document the separate visual and anatomical checks. Species-level likeness, load-bearing behavior and motion remain limited to the evidence identified for each family.

To repeat structural qualification from the repository root:

```sh
python3 - <<'PY' > /tmp/phase-d-parts.txt
import json
with open("research/part_records.json") as source:
    rows = json.load(source)["phase_a_audit"]["parts"]
for part_id, row in rows.items():
    if "phase_d" in row:
        print(part_id)
PY
xargs blender -b -t 2 --python-exit-code 1 -P tools/qualify_parts.py -- \
    --out out/phase-d-qualification < /tmp/phase-d-parts.txt
blender -b -t 2 --python-exit-code 1 -P tools/part_json.py -- --check
blender -b -t 2 --python-exit-code 1 -P pf.py -- test
```

Phase E covers library-wide anatomical tolerances, rest poses, fit and documentation. The per-family limitations identify the remaining specimen and fit questions.
