# Construction benchmarks

These files freeze the trial rules and briefs for [phase 8 of the
construction roadmap](../construction-roadmap.md#phase-8) before any
baseline is recorded. A baseline recorded under different rules is a
different series, and its results are never compared with this one.

- [`rules.json`](rules.json) pins the agent context, tools, limits and
  scoring. The two `PIN BEFORE THE FIRST BASELINE` values, the agent model
  and its effort setting, are filled in once by the maintainer who records
  the first baseline. From then on they change only with a new series.
- [`briefs.json`](briefs.json) holds the 12 briefs from the roadmap's
  benchmark matrix. Each brief has its required features, actions, camera
  views, scale and acceptance measurements with tolerances.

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
