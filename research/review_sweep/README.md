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

## First run

Full results: [findings.md](findings.md), from `python3 tests/review_sweep.py` on this commit's checks. 376 subjects: 255 clean, 117 flagged, 0 errors, 4 skipped (core body plans).

| Finding | Count | Parts | Likely cause |
| --- | --- | --- | --- |
| `hidden` | 120 | 76 | Islands sealed inside another surface. Check whether each is waste geometry or a placement fault. |
| `buried` | 81 | 53 | Under 25% visible at the default placement on a quadruped. Either the part or its default mount (`hint`) needs fixing, or the part only suits another host. |
| `detached` | 18 | 12 | Gaps over 0.005 × body length. Many-island parts (spines, covert trains) need individual inspection. |
| `warning: … cannot reach the ground` | 14 | 7 | Setup: limb families added mid-flank on a quadruped. |
| `warning: incompatible tip` | 11 | 11 | Setup: non-foot tips swapped onto the quadruped's fore leg. |
| stock rigs | 2 | 1 | `rig:winged_biped`: `hidden:wing_0` and `hidden:wing_m_0`. |

Spot checks against renders, all consistent with the finding:

| Subject | Finding | Status | Note |
| --- | --- | --- | --- |
| part:coiling_siphoning_proboscis | `buried:P_x` (3%) | defect (placement) | Not visible at all at the default mount; sunk into the head. |
| part:rotating_ocular_turret | `buried:P_x` (11%) | defect (placement) | Only a small nub shows on the side of the head. |
| part:eversible_palpal_adhesive_pad | `hidden:P_x` | untriaged | A small piece shows on the back; the flagged island is a separate, sealed one. |
| part:brow_ridge | `detached:P_x` | untriaged | Ridges sit on the head; a 9 mm gap is plausible but not confirmed at render resolution. |
| part:jaws_toothed | `hidden:P_x`, `hidden:P_x_jaw` | untriaged | 80 small islands (about 6 × 1 × 2 mm) lie inside the jaw shells, agreed from 7 ray directions; the visible teeth are separate islands. Likely embedded tooth roots. |

No check has been narrowed as a misfire yet. The remaining flagged rows in `findings.md` are untriaged.
