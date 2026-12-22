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
   one brief and its references, then stop it at the wall-clock limit. The
   runner records the start and the finish.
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

Every command takes `--repo DIR` unless it runs inside the checkout. The
runner directory (`RUNNER`) is the runner's, outside every pack: `prepare`
refuses one inside the packs, and nothing an agent writes is read for a
field the runner owns.

```sh
globberator benchmark validate
globberator benchmark prepare --out PACKS --runner RUNNER --revision SHA --brief cat,frog --engine ./target/release/globberator
globberator benchmark start  --runner RUNNER --pack PACKS/cat --kind first --model MODEL --effort EFFORT [--hardware TEXT]
#   ... launch the agent as handoff.json's `launch` says, with PACKS/cat as the working directory ...
globberator benchmark finish --runner RUNNER --record cat-first-1 --outcome completed --exit-code 0
globberator benchmark score  RUNNER/runs/cat-first-1   # writes score.json; --no-render skips the review renders
globberator benchmark ledger RUNNER                    # first, assisted, corrected, regression, per brief
```

- `prepare` writes one pack per brief: `INSTRUCTIONS.md`, `bin/globberator`,
  an empty `delivery/`, a self-report stub `run.json`, and `workspace/` with
  only the allowed context and `workspace/BRIEF.json`. It records in
  `RUNNER/prepared/BRIEF.json` the engine revision and binary digest, the
  library lock and the digest of the workspace tree, and writes
  `RUNNER/handoff.json` with each run's exact working directory, files to read,
  engine path and tools. Build the engine from the revision it names.
- `start` verifies the pack against `prepared/` (binary, workspace tree,
  series) and writes `RUNNER/runs/BRIEF-KIND-N/start.json`: the model and
  effort the runner launched, the engine and library, the hardware, the
  limits and the start time. A model or effort other than the series' is
  recorded and the run is rejected, never counted. A second `first` run for a
  brief is refused; a rerun is `assisted`, `corrected` or `regression`.
  `--kind readiness` records a clean-room smoke that is excluded from the
  ledger.
- The agent delivers `delivery/creature.glb` and `delivery/recipe.json` in
  its pack and may write `run.json`, a self-report (`assisted_with`,
  `blocked_requirements`, `first_geometry_choice`, ...). It decides no
  outcome, agent, engine, library or time.
- `finish` records the end: the elapsed time, the outcome (a `completed`
  claim past the wall-clock limit is a `timeout`), whether the engine binary
  changed (the run is then assisted), and a copy of the delivery and
  self-report with their digests. `score` fails a delivery that differs from
  the recorded digest.
- `score` decodes the GLB on its own: the measures, and every required action
  as a clip that plays and passes the export's blocking gates (below). A run
  is `pass` only when the measures and actions pass, no requirement is listed
  as blocked, and an independent reviewer's `review.json` exists. Until then
  it is `pending_review`; with a blocked requirement it is `blocked`.
- The reviewer works from `score/review/` and `BRIEF.json`, not from the
  recipe or the run record, and writes `review.json` (`reviewer`,
  `names_subject`, `recorded_before_reveal`, `features`, `observations`).
- `ledger` walks every record with a `start.json`, so a run that started and
  timed out, crashed or left no export or score still counts. Its status
  comes from the records when no current scorecard exists. Agent mismatches
  and duplicate firsts are listed under `rejected`, readiness under
  `excluded`. A missing or mismatched author note with a runner-recorded digest
  is an `invalid_record`: the ledger counts it separately, cannot support the
  brief from it, and still reserves its original first-attempt slot if no
  runner-owned evidence marks it assisted. An intact malformed note is
  advisory, and a note never collected at finish is optional.
  `ledger` refuses to total two engine revisions unless
  `--across-revisions` is given.

### How `ground_contacts` is read

The gate is the number of distinct intended support regions in the delivered
GLB, read over the whole cycle of the first non-idle locomotion action, not at
a frame. The clip is sampled at 32 evenly spaced times. At each sample a
ground region is a connected set of triangles within 0.01 body lengths of the
floor (y = 0), merged with regions under 0.05 body lengths apart. A foot's
identity is where its vertices sit in the rest pose on the ground plane, so
the same foot is one support whenever it is down, and a coincident duplicate
counts once. A support is intended when it is on the ground in at least 0.1 of
the samples. That count, and nothing else, is compared with the brief's range
and tolerance. The result reports each support's stance fraction, the
concurrent count (min, max, mean, reported and never gated), and, as a
diagnostic only, the first-frame and at-rest region counts. Moving the loop's
seam, rotating the phase, or inserting a held frame changes none of the gated
numbers.

### What blocks a required action

An action passes when its clip is present, plays (finite samples over a
positive duration) and the export has no blocking failure for it. The gates
applied are the GLB-only ones the engine already runs on its own builds:
loop closure, planted feet that slide or sink more than 0.01 of the height,
and skin more than 3 mm below the floor on any LOD in a grounded clip. A
socket-structure failure fails every action. The geometry gate and joint
limits need the agent's recipe and are not applied. Warnings, clipping and
motion audit findings remain advisory, as does everything a reviewer judges.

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
