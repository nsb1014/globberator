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

Look at each flagged asset (`pf part`, `pf render`) and record it below:

- **defect**: the asset is wrong. Fix it through the research process; library part files are never edited by agents during a build.
- **setup**: an artifact of the sweep's mounting, not the part.
- **misfire**: the check is wrong. Narrow the check and add a planted-defect test that still catches the real flaw.

| Subject | Finding | Status | Note |
| --- | --- | --- | --- |
| part:jaws_toothed | `hidden:P_x`, `hidden:P_x_jaw` | untriaged | 80 small islands (about 6 × 1 × 2 mm) lie inside the jaw shells, agreed from 7 ray directions; the visible teeth are separate islands. Likely embedded tooth roots. |

The full results table is added after the first complete run.
