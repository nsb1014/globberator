# Phase 8 acceptance: independent construction benchmarks (harness and pilots)

Evidence for [phase 8 of the construction roadmap](../construction-roadmap.md#phase-8).
This page covers what could be built and checked without the benchmark's
agent. **No unattended run has happened and no baseline exists.** The series
is pinned to `gpt-6.3-astra` at `medium`; the team that built the harness does
not have that model, so the runs are handed to the reviewer (see
[the handoff](#handoff-for-the-unattended-runs)). Nothing here substitutes
another model or estimates how that agent would score.

```sh
cargo test --manifest-path rust/Cargo.toml --locked --release --workspace
cargo build --manifest-path rust/Cargo.toml --locked --release -p gb-cli
rust/tools/phase8_evidence.sh rust/target/release/globberator work/phase8-evidence
```

The script runs the four Phase 8 test files with their scratch directories
inside `WORK_DIR`, then reads the harness and both pilots back through the
command line. Everything it writes (recipes, GLBs, renders, cross-sections,
overlays) stays under `WORK_DIR` and is not committed. Values below are from
checkout `e8ec256`, the last code change; later commits add this page, the
script and documentation only. The workspace suite had 323 passed, 0 failed and 1 ignored (the ignored test predates Phase 7); the 18 new tests are the 11 harness probes, 4 mounting-pilot tests and 3 shape-pilot tests.

## The frozen series

`globberator benchmark validate` hashes three files and compares them with
`docs/benchmarks/lock.json`:

| File | sha256 (first 16) | Holds |
| --- | --- | --- |
| `rules.json` | `3eeef17fc9906853` | agent, effort, limits, scoring, assistance rules |
| `briefs.json` | `cb79ded63d1b7d10` | the 12 briefs, features, actions, measures, tolerances |
| `runner.json` | `143e9882a402dd65` | allowed context, instructions, expected artifacts, how each measure is read |

`README.md` is not hashed. A changed file, or a `runner.json` that names a
different agent, fails validation even with a fresh lock (tests
`the_series_is_locked_and_a_change_to_it_is_detected`). A run recorded by
another agent or effort is `invalid_series`, listed under `rejected` and never
counted (`a_reviewed_first_run_is_the_only_support_and_substitutions_are_rejected`).

## The scorer, on exports whose answers are known

The scorer decodes the delivered GLB without rebuilding the recipe. It reads
the brief's two acceptance measures, checks that each required action is a clip
that decodes and plays with finite poses, and records the motion audit without
gating on it. `pass` also needs an independent reviewer's `review.json`;
without one the status is `pending_review`.

The stock quadruped against the cat brief is a probe of the scorer, not a
baseline and not an agent run:

| Reading | Value | Brief |
| --- | --- | --- |
| `height_to_length` | 0.77657 (fail) | 0.45–0.7, tolerance 0.05 |
| `ground_contacts` | 4 (pass) | 4 |
| Actions | `idle`, `walk`, `trot` play; `stalk` is missing (fail) | the brief's list |
| Declared vs measured length | 0.5 m vs 0.8946 m, ratio 1.789 | recorded |
| Status | `fail`, reviewer record `pending` | |

Probe tests: a synthetic scene with known ground regions, seeded faults (a
clip with non-finite poses, a file that is not a GLB, no delivery, a timeout or
crash with a GLB present, and another agent's run) that fail or reject the run
instead of stopping the scorer, and the ledger's arithmetic (started runs
in the denominator, `not_run` out, first / assisted / corrected / regression
columns kept apart, two engine revisions refused without `--across-revisions`).

### What the evidence cannot settle: `ground_contacts` at frame 0

`ground_contacts` counts connected surface regions within 0.01 body lengths of
the floor at the first non-idle action's first frame, merging regions less
than 0.05 body lengths apart on the ground plane (an arched paw touches at
heel and toe). A staggered gait has swing feet at frame 0. On the six-leg test
fixture that reading gives 4 at the walk's first frame, 2 at rest and 3–4 over
16 samples of the cycle. On the stock quadruped it gives 4 at frame 0, 4 at
rest and 3–4 over the cycle. The score records the at-rest count and the
cycle's min and max beside the gated value. Which reading gates is a
frozen-file change, so it needs the reviewer's ruling before the runs start.

## The run pack

`benchmark prepare --brief cat` copies the allowed context and nothing else:
36 files under `workspace/` (the repository guide, engine docs and the Blender
and test guides), with `rust/examples`, `docs/benchmarks`,
`docs/construction-evidence`, the roadmap, `work` and `.globberator` absent.
It writes `BRIEF.json`, `INSTRUCTIONS.md`, a prefilled `run.json`, the engine
at `bin/globberator` with its sha256, and `handoff.json` naming the
revision and the library lock (`41ad726b880fef75…`). The engine digest in the
handoff is of the binary built here (`46f34d2f6b091d97…`); the reviewer's
build will differ and must be re-recorded.

## Mounting pilot

Dev-only, not part of the frozen scoring. The host is the blank template's
trunk. Two swept parts sit on it as separate shells: the library
`unicorn_spiral_horn`, and a project-local `spur`, derived with
`preset derive local-part` from the horn and edited (size 0.6, length 0.9,
mount station 0.3) before `preset apply`.

The engine has no cutaway or seating readout, so one command was added,
`mount review` ([documented](../../rust/docs/creature-assembly.md#review-how-a-part-sits-in-its-host-pilot)).
It reports `seating` and `tip` separately and writes a cross-section PNG
(host grey, seated part blue, exposed part orange).

| Edit | Horn seated fraction | Seated depth | Tip angle from host normal | Tip elevation | `spur` seated (control) |
| --- | --- | --- | --- | --- | --- |
| none | 0.308 | 0.0377 | 8.56° | 81.50° | 0.350 |
| `inset` 0.06 | 0.212 | 0.0230 | 8.62° | 81.36° | 0.350 |
| `rot` [25,0,0] | 0.319 | 0.0471 | 33.05° | 56.96° | 0.350 |
| inset edit undone | 0.308 | 0.0377 | 8.56° | 81.50° | 0.350 |

The inset moved seating by 0.096 of the surface and the tip by 0.06°. The
rotation moved the tip by 24.5° and seating by 0.011, though it did change
the seated depth (0.0377 to 0.0471), so the two groups are separate readings
and not fully independent controls. The undo is a `set` of the whole part back
to its earlier value and leaves the recipe identical to the original; `apply`
has no `unset`, so a `set` to `null` is rejected (`inset must be a number`).
The unedited `spur` is unchanged throughout.

Time from edit to usable preview (apply, rebuild, review, cross-section) was
1.3–1.6 s per edit on this machine. The scripted sequence is three edits
(`inset`, `rot`, undo), each one `apply` and one `mount review`, after a
three-command setup (`new`, `preset derive`, `preset apply`). Finding the right
controls took further exploratory calls that were not counted exactly. The
agent had to guess three things:

- which control moves seating (`inset`, found in the layout code, since the
  mount's `depth` had no effect on an independent shell);
- how to undo a `set` on a key that was absent;
- that `independent` is needed to get a shell at all: a `joined` part reports
  `separateShell: false` with 63 seam triangles and no depth.

Points of uncertainty:

- The tip angle for a fused part used the nearest host vertex's normal and read
  58.44° on a horn that points almost straight up (81.74° elevation), so it is
  unreliable there. The doc says to treat it as approximate.
- The `inset` edit's splay changed from 1.78° to −4.22° while the tip angle
  changed 0.06°; splay on a near-vertical tip is noise.
- The ray-parity inside test assumes closed host and part shells. A leaking
  shell would misreport seating. No leaking case was tested.

Whether `mount review` is kept, folded into `render` or dropped is left to
Phase 9.

## Shape pilot

Dev-only. The reference and candidate are both the stock quadruped, so the
reference is known exactly. The side and front views come from
`reference render` and are locked once with `reference lock`; every
comparison below reports the same `lockId`. The front view is held out, and an
eye landmark is placed from the region image's centroid.

| Candidate | Side IoU | Eye landmark error (side / front) | Region findings and owner |
| --- | --- | --- | --- |
| reference | 1.0000 | 0.0014 / 0.0081 | none |
| snout radius z 0.11 → 0.16 | 0.9953 | 0.0014 / 0.0081 | `snout` IoU 0.713, `/parts/1`, "longer along z by 0.0500"; `nose` IoU 0.059, `/parts/2` |
| snout edit back to 0.11 | 1.0000 | 0.0014 / 0.0081 | none |
| eye offset z 0.15 → 0.19 | 1.0000 (both views) | 0.0199 / 0.0321 | `eye_L` IoU 0 (side), `/parts/3`; `head` IoU 0.901 (front), `/parts/0` |
| eye edit to z 0.17 | 1.0000 | 0.0100 / 0.0196 | `eye_L` IoU 0.128, 0.192 |
| eye edit to z 0.15 | 1.0000 | 0.0014 / 0.0081 | none |

- **A silhouette mismatch.** The long snout cost 0.5% of whole-view IoU. The
  region finding named the part and its UID and the direction, and the
  suggestion listed the three radii, including `/parts/1/params/radii/2`,
  which is the one edited. One edit at the same lock cleared every finding.
  `reference propose` fitted the side view in 20 evaluations (12.0 s) and
  moved radii 0 and 2 to 0.04875 and 0.12, the bound of its search, not the
  true 0.065 and 0.11. It improved the side IoU to 0.9992.
- **The internal eye shift.** The silhouette is unchanged (IoU 1.0 in both
  views), so a whole-view score cannot see it. The landmark error rises and the
  `eye_L` region reports an IoU of 0 at the side. The edit toward the
  reference reduced the landmark error in steps and the final edit restored
  every measure at the same lock.
- **`propose` has nothing to fit here.** Its objective is the silhouette, which
  already matches, so on the eye shift it evaluated once and changed nothing
  (2.0 s). The finding's suggested controls are the eye's radii, while the
  edit that fixes it is its `offset`.

Time from edit to a locked comparison was 0.55–0.58 s, using 2 commands (`apply`,
`reference compare --against`).

Points of uncertainty:

- The `nose` finding on the long snout is not an error in the nose: the longer
  snout occludes it under the depth test. After the snout was fixed the nose
  finding disappeared with no nose edit, and after `propose` fixed part of the
  snout the nose IoU recovered from 0.059 to 0.874.
- The `head` finding in the front view on the eye shift (IoU 0.901) is likewise
  the eye's pixels being a different region, not a head change.
- The eye's finding wording is "longer along z … longer along y" for a pure
  shift, and the suggestion offers radii. The agent had to know to edit
  `offset`.
- A smaller shift (z 0.12) buries the eye in the head: `eye_L` is "absent on
  the model" and the landmark is unavailable. That is a different failure
  from a shift.
- The pilot's reference is a render of the same engine. It shows that the
  tools locate a known change, not how they behave on a drawing or photograph.

## Handoff for the unattended runs

Nothing was run with the benchmark's agent. For the reviewer to coordinate:

1. Check out the revision this PR names and build the engine:
   `cargo build --release --locked -p gb-cli`. `benchmark validate` must pass.
2. `globberator benchmark prepare --out RUNS --revision SHA --brief BRIEF[,BRIEF…] --engine target/release/globberator`.
   Give each agent only its `RUNS/BRIEF` folder, with `gpt-6.3-astra` at
   `medium` and the limits in `handoff.json`.
3. Expect `delivery/creature.glb`, `delivery/recipe.json` and `run.json` back.
4. Score each first-run delivery before any feedback with
   `globberator benchmark score RUNS/BRIEF`. An independent reviewer writes
   `review.json` from `score/review/`, then `score` is run again.
5. Run assisted reruns in separate folders (`kind` `assisted` or `corrected`).
   Count crashes and timeouts. List a requirement the engine cannot meet under
   `blocked_requirements`.
6. `globberator benchmark ledger RUNS/*`. Holdout briefs are not in this
   repository and stay with the reviewer until tuning is closed.

## What this does not claim

- No baseline, success rate or support matrix exists; every brief is `not_run`.
- The scorer has not seen an agent-built GLB. Its readings are checked on the
  stock quadruped, a six-leg fixture and synthetic scenes.
- `ground_contacts` frame 0 may need a different gate (above).
- The pilots use one host, one library part, one local part and one reference
  built from the engine itself.
- The deferrals recorded in the roadmap carry over: the 1 cm clearance
  symmetry is deferred and not met, and sliding attachments, patch loads,
  authored root-hinge limits and the LOD recheck for authored branches
  remain unsupported.
- Phase 9 needs its own clearance.
