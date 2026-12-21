# Construction benchmarks

These files freeze the trial rules and briefs for [phase 8 of the
construction roadmap](../construction-roadmap.md#phase-8) before any
baseline is recorded. A baseline recorded under different rules is a
different series, and its results are never compared with this one.

- [`rules.json`](rules.json) pins the agent model (`gpt-6.3-astra`) and
  effort setting (`medium`) for the initial series, along with the context,
  tools, limits and scoring. Changing any of them starts a new series.
- [`briefs.json`](briefs.json) holds the 12 briefs from the roadmap's
  benchmark matrix. Each brief has its required features, actions, camera
  views, scale and acceptance measurements with tolerances.
- [`runner.json`](runner.json) freezes the run harness: the context an agent
  may see, the instructions it gets, the artifacts a run delivers and how the
  scorer reads each measure.
- [`lock.json`](lock.json) holds the hash of those three files.
  `globberator benchmark validate` fails when any of them, or the pinned
  agent, differs from the lock. This README is not hashed.

## Scoring a run

1. Start a fresh agent with only the context `rules.json` allows. Give it
   one brief and its references, then stop it at the wall-clock limit.
2. Score the first unattended run before anyone gives feedback. Use the
   delivered GLB, decoded and played back independently of the editable
   recipe. Check every required feature in the brief's camera views,
   every required action as a clip, and every acceptance measurement.
3. Count every started run in the denominator. Failures, crashes and
   timeouts count as fails.
4. Report assisted runs, using any tool `rules.json` lists under
   `assisted_if_used`, in a separate column. Report runs corrected after
   feedback in another column. Neither replaces the first run.
5. Give an independent reviewer the clay turntable and playback without
   the construction method. Record what they identify before revealing it.

## Running the harness

Every command takes `--repo DIR` unless it runs inside the checkout.

```sh
globberator benchmark validate
globberator benchmark prepare --out RUNS --revision SHA --brief cat,frog --engine ./target/release/globberator
globberator benchmark score RUNS/cat            # writes RUNS/cat/score.json; add --no-render to skip the review renders
globberator benchmark ledger RUNS/*             # first, assisted, corrected, regression, per brief
```

- `prepare` writes one folder per brief with only the allowed context under
  `workspace/`, the brief, `INSTRUCTIONS.md`, a prefilled `run.json`, the
  engine at `bin/globberator` (with its digest) and a `handoff.json` that
  names the revision and the library lock. Build the engine from the same
  revision it names.
- The agent delivers `delivery/creature.glb` and `delivery/recipe.json` and
  records the run in `run.json`: `outcome` is `completed`, `timeout`, `crash`
  or `blocked`, and a requirement the engine cannot meet is listed under
  `blocked_requirements` instead of being dropped from the brief.
- `score` decodes the GLB on its own: the two measures, every required action
  as a clip that plays, and the motion audit, which is recorded but does not
  gate. A run is `pass` only when the measures and clips pass and an
  independent reviewer's `review.json` exists. Until then it is
  `pending_review`. A run by another agent or effort is `invalid_series`, is
  listed under `rejected` and is never counted.
- The reviewer works from `score/review/` and `BRIEF.json`, not from the
  recipe or the run record, and writes `review.json` (`reviewer`,
  `names_subject`, `recorded_before_reveal`, `features`, `observations`).
- A started run is in the denominator. `not_run` is not. `ledger` refuses to
  total two engine revisions unless `--across-revisions` is given.

### How `ground_contacts` is read

A foot is a connected surface region within 0.01 body lengths of the floor
(y = 0) in the first non-idle action's first frame, with regions less than
0.05 body lengths apart on the ground plane merged (an arched paw touches at
heel and toe). Read at frame 0, a tripod or ripple gait has swing feet, so
the count can be below the number of feet: the six-leg test fixture gives 4
at its walk's first frame, 2 at rest and 3–4 over the cycle. The score
records the at-rest count and the cycle's minimum and maximum beside the
gated value. Whether the gate should be the first frame, the cycle minimum or
the maximum is a change to `rules.json` and `runner.json`, and so a new
series.

## Holdouts

Final support claims use fresh holdout briefs written after tuning ends.
Each covers a matrix row's construction challenge with changed proportions
or joint counts. Holdouts stay out of this repository until they have been
run once under these rules. Rerunning a known failure is a regression
test, not a holdout.

## Reference images

All 12 briefs are text-only. An image may be added before the first
baseline, but only with its source and redistribution permission recorded
in the brief's `references.images` entry.
