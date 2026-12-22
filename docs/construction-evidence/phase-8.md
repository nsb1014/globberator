# Phase 8 acceptance: independent construction benchmarks (harness and pilots)

Evidence for [phase 8 of the construction roadmap](../construction-roadmap.md#phase-8).
This page records harness and pilot evidence, plus a separate shared-author
roster review. **There is no valid frozen independent baseline.** The series is
pinned to `gpt-6.3-astra` at `medium`; see [the handoff](#handoff-for-the-unattended-runs)
for the launch and scoring protocol. The shared-author roster is not a
substitute for that protocol.

```sh
cargo test --manifest-path rust/Cargo.toml --locked --release --workspace
cargo build --manifest-path rust/Cargo.toml --locked --release -p gb-cli
rust/tools/phase8_evidence.sh rust/target/release/globberator work/phase8-evidence
```

The script runs the five Phase 8 test files with their scratch directories
inside `WORK_DIR`, then reads the runner's launch path, the preflight controls and
both pilots back through the command line. Everything it writes (recipes,
GLBs, renders, cross-sections, overlays) stays under `WORK_DIR` and is not
committed. The workspace suite had 331 passed, 0 failed and 1 ignored (the ignored test predates Phase 7); the Phase 8 tests are 11 harness probes, 8 preflight controls, 4 mounting-pilot tests and 3 shape-pilot tests.

## The frozen series

`globberator benchmark validate` hashes three files and compares them with
`docs/benchmarks/lock.json`:

| File | sha256 (first 16) | Holds |
| --- | --- | --- |
| `rules.json` | `3eeef17fc9906853` | agent, effort, limits, scoring, assistance rules |
| `briefs.json` | `882e6be00d6a09cb` | the 12 briefs, features, actions, measures, tolerances |
| `runner.json` | `b3f3ee6121c20ce5` | allowed context, instructions, expected artifacts, runner records, how each measure is read |

The series is `astra-medium-2`. It replaces `astra-medium-1`, which was
relocked after the reviewer's preflight, before any run and with no baseline,
so nothing was invalidated. Only the `ground_contacts` wording in
`briefs.json` and the runner's sections changed. The agent, the budgets, the
action requirements, the ranges and tolerances and the unseen holdouts are
as before.

`README.md` is not hashed. A changed file, or a `runner.json` that names a
different agent, fails validation even with a fresh lock (tests
`the_series_is_locked_and_a_change_to_it_is_detected`). A run recorded by
another agent or effort is `invalid_series`, listed under `rejected` and never
counted (`a_reviewed_first_run_is_the_only_support_and_substitutions_are_rejected`).

## The scorer, on exports whose answers are known

The scorer decodes the delivered GLB without rebuilding the recipe. It reads
the brief's acceptance measures, checks that each required action is a clip
that decodes, plays with finite poses and has no blocking failure in the
export, and records the motion audit without gating on it. `pass` also needs
an independent reviewer's `review.json`; without one the status is
`pending_review`. It reads the agent, engine, outcome and times from the
runner's records, never from the agent's `run.json`.

The stock quadruped against the cat brief, taken through the runner's own
`prepare`, `start`, `finish`, `score` and `ledger`, is a probe of the harness,
not a baseline and not an agent run:

| Reading | Value | Brief |
| --- | --- | --- |
| `height_to_length` | 0.77657 (fail) | 0.45–0.7, tolerance 0.05 |
| `ground_contacts` | 4 (pass) | 4 |
| Actions | `idle`, `walk`, `trot` pass; `stalk` is missing (fail) | the brief's list |
| Declared vs measured length | 0.5 m vs 0.8946 m, ratio 1.789 | recorded |
| Status | `fail`, reviewer record `pending` | |

Probe tests: a synthetic scene with known ground regions, seeded faults (a
clip with non-finite poses that fails its own action and no other, a file that
is not a GLB, no delivery, a timeout or crash with a GLB present, and another
agent's run) that fail or reject the run instead of stopping the scorer, and
the ledger's arithmetic (started runs in the denominator, `not_run` out,
first / assisted / corrected / regression columns kept apart, two engine
revisions refused without `--across-revisions`).

## Preflight response (series `astra-medium-2`)

The reviewer held the scored runs on four items. Each is answered with a
change, a control and a test. Test names are in
`benchmark_preflight_v8.rs` unless noted.

### 1. `ground_contacts`: a phase-independent support protocol

The first locomotion frame is no longer the gate. It rewards moving the loop
seam or inserting a held frame, and it is kept only as `diagnostic`. The
briefs' support counts and actions are unchanged. The protocol, recorded in
`runner.json`:

- Sample the first non-idle locomotion clip at 32 evenly spaced times over one
  cycle. At each sample a ground region is a connected set of triangles within
  0.01 body lengths of y = 0, merged within 0.05 body lengths on the ground
  plane.
- Identify a foot by where its vertices sit in the rest pose on the ground
  plane (single linkage within 0.05 body lengths), not by where it is in a
  frame. A coincident duplicate counts once.
- A support is intended when it is on the ground in at least 0.1 of the
  samples. The count of intended supports is the gated value. Each support's
  stance fraction is reported.
- The concurrent count (min, max, mean) and the first-frame and at-rest
  counts are reported and never gated.

Controls, each built from the six-leg fixture (the tests and the evidence
script build the same recipes):

| Control | Brief range | Supports counted | Pass | Concurrent min/max | First frame (diagnostic) |
| --- | --- | --- | --- | --- | --- |
| alternating tripod gait | 6 | 6 | yes | 3 / 6 | 6 |
| the same plus a coincident duplicate leg | 6 | 6 | yes | 2 / 6 | 6 |
| middle pair removed (a missing support) | 6 | 4 | no | 2 / 4 | 4 |
| one paw held off the ground for the whole clip | 6 | 5 | no | 2 / 5 | 5 |
| alternating tripod gait against a four-leg brief (an extra support) | 4 | 6 | no | 3 / 6 | 6 |
| middle pair removed against a four-leg brief | 4 | 4 | yes | 2 / 4 | 4 |

`the_support_count_does_not_depend_on_the_phase_of_the_loop` samples the
alternating gait at eight phase offsets (and at 32 and 64 samples): the count
is 6 every time, while a literal frame count reads 6, 6, 3, 3, 6, 6, 3, 3 and
so would pass or fail the same creature depending on where the loop starts.
`missing_lifted_and_duplicate_supports_are_each_read_for_what_they_are` covers
the other controls and scores them through a brief. Shortening the middle
legs is not a missing-support control: the planner re-plants them and the
count stays six.

### 2. Playback is not the bar: blocking gates on each required action

A present clip with finite samples no longer passes by itself. `score` applies
the GLB-only gates the engine already runs on its own builds
(`gates::export_clip_gates`) to each required action: loop closure, planted
feet that slide or sink more than 0.01 of the height, and skin more than
3 mm below the floor on any LOD in a grounded clip. A socket-structure failure
fails every action. The geometry gate and joint limits need the agent's recipe
and are not applied; warnings, clipping and audit findings and anything a
reviewer judges stay advisory. A clip that cannot be sampled fails its own
action only (`gates/floor.rs` now reports a failing row instead of an error).

Control (`a_seeded_finite_defect_blocks_its_action_and_the_clean_control_passes`):
one export carries four clips that all play with finite samples.

| Clip | Defect | Result |
| --- | --- | --- |
| `idle` | none | pass |
| `stride_short` | none (clean control) | pass |
| `slip` | a planted paw slides 8 cm along the ground | fail: planted feet neither slide nor sink |
| `sunk` | the pelvis sits 10 cm low | fail: skin stays above the floor (all three LODs) and planted feet |

The status of the run is `fail`; judged on `idle` and `stride_short` alone,
the same export passes its action gates. A requirement the agent lists as
blocked cannot reach `pass` (`a_blocked_requirement_cannot_reach_pass`): with
every measure, every action and a complete review passing, the status is
`blocked`, and `pass` without it.

### 3. The runner owns the record

`benchmark prepare --runner RUNNER` writes what it expects (engine revision
and binary digest, library lock, workspace digest) to `RUNNER/prepared/`,
outside every pack, and refuses a runner directory inside the packs. `start`
verifies the pack against it and records the model and effort the runner
launched. `finish` records the outcome, the elapsed time against the limit,
whether the engine binary changed, and a copy of the export with its digest.
`score` and `ledger` read those, not `run.json`, which is now only the agent's
self-report. The ledger walks every `start.json`, so a started run with no
export, no finish or no score is counted.

Tests: another model is recorded and not counted; an agent that writes
`outcome`, another effort, a forged revision and one minute into its own
`run.json` changes none of them; a second first run is refused; a replaced
engine binary sets `engine_binary_changed` and the run is assisted; a delivery
replaced after `finish` fails the digest check; a `completed` claim after the
two-hour limit is a `timeout`; a workspace changed before `start` does not
start; one run that never finished, one that crashed with no export and one
finished but never scored are all in the first-run denominator, with
`unfinished` and `unscored` counted, and a readiness run is excluded
(`the_runner_owns_the_outcome_the_agent_and_the_clock`,
`a_run_past_the_wall_clock_is_a_timeout_even_when_it_claims_to_have_completed`,
`a_workspace_changed_before_the_start_does_not_start`,
`started_runs_without_an_export_or_a_score_are_counted`).

### 4. Clean-room readiness smoke

Run with the final binary (`--kind readiness`, so the ledger excludes it). The
smoke is not a scored creature and not a holdout; it only shows that the
launch path works with nothing else on the machine.

```sh
globberator benchmark prepare --out PACKS --runner RUNNER --revision SHA --brief cat --engine globberator
globberator benchmark start --runner RUNNER --pack PACKS/cat --kind readiness --model gpt-6.3-astra --effort medium --hardware smoke
cd PACKS/cat && mkdir -p .home
E="env -i PATH=/usr/bin:/bin HOME=$PWD/.home"
$E ./bin/globberator help
$E ./bin/globberator new --out work/quad.json --template quadruped
$E ./bin/globberator search horn
$E ./bin/globberator describe --part unicorn_spiral_horn
$E ./bin/globberator run init work/r --recipe work/quad.json --brief smoke
$E ./bin/globberator run candidate work/r work/quad.json --note smoke --rig-only
$E ./bin/globberator animations list work/quad.json
$E ./bin/globberator build work/quad.json --out delivery --lods 6000,3000,1200 --texture 128
globberator benchmark finish --runner RUNNER --record cat-readiness-1 --outcome completed --exit-code 0
globberator benchmark score RUNNER/runs/cat-readiness-1 --no-render
globberator benchmark ledger RUNNER
```

- **Working directory:** `PACKS/cat`. **Read:** `INSTRUCTIONS.md`,
  `workspace/BRIEF.json`, `workspace/AGENTS.md`. **Binary:** `./bin/globberator`
  (library embedded; no checkout, Cargo or Blender). **Tools:** the CLI or MCP,
  `python3 pf.py rust`, reads and writes in the pack, viewing its own renders.
- **Artifacts:** `PACKS/cat/delivery/creature.glb` and `delivery/recipe.json`,
  and an optional `PACKS/cat/run.json`. The runner's side is
  `RUNNER/runs/NAME/` with `start.json`, `finish.json`, `delivery/` and
  `self_report.json`, then `review.json` and `score.json`.
- **Result:** every command ran from a stripped environment with the 36-file
  context. `finish` recorded `completed` with the binary unchanged; `score`
  read the runner record and failed the stock quadruped as the cat (as
  expected); `ledger` listed the run under `excluded` with `started` 0. The
  smoke found one real problem: the instructions named `BRIEF.json` and
  `AGENTS.md` at the pack root, where they are not (they are under
  `workspace/`). That is fixed in `runner.json`.

## The run pack

`benchmark prepare --brief cat` copies the allowed context and nothing else:
36 files under `workspace/` (the repository guide, engine docs and the Blender
and test guides), with `rust/examples`, `docs/benchmarks`,
`docs/construction-evidence`, the roadmap, `work` and `.globberator` absent.
It writes `workspace/BRIEF.json`, `INSTRUCTIONS.md`, a self-report stub
`run.json` and the engine at `bin/globberator`. The runner's own
`RUNNER/prepared/cat.json` holds the revision, the binary digest, the
library lock (`41ad726b880fef75…`) and the workspace digest, and
`RUNNER/handoff.json` names each run's launch. The engine digest is of the
binary built here (`25b61837fd9d2f60…`); the reviewer's build will differ
and the pack must be prepared with it.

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

The independent launch was interrupted by a cloud executor reset. Three
starts were observed, but the original ledger and deliveries did not survive;
this is an infrastructure interruption, not scored model failures. Nick
chose not to restart. This handoff remains the procedure for a future run:

1. Check out the revision this PR names and build the engine:
   `cargo build --release --locked -p gb-cli`. `benchmark validate` must pass.
2. `globberator benchmark prepare --out PACKS --runner RUNNER --revision SHA --brief BRIEF[,BRIEF…] --engine target/release/globberator`.
   `RUNNER` must be outside `PACKS` and not writable by the agent.
3. Per run: `benchmark start --runner RUNNER --pack PACKS/BRIEF --kind first --model MODEL --effort EFFORT`,
   launch the agent as `RUNNER/handoff.json` says (working directory
   `PACKS/BRIEF`, `gpt-6.3-astra` at `medium`), then
   `benchmark finish --runner RUNNER --record NAME --outcome O`.
4. Expect `delivery/creature.glb`, `delivery/recipe.json` and an optional
   `run.json` self-report. Score each first run before any feedback with
   `globberator benchmark score RUNNER/runs/NAME`. An independent reviewer
   writes `review.json` from `score/review/`, then `score` is run again.
5. Start assisted reruns as another kind (`assisted`, `corrected`,
   `regression`). Count crashes and timeouts. A requirement the engine cannot
   meet is listed by the agent under `blocked_requirements`.
6. `globberator benchmark ledger RUNNER`. Holdout briefs are not in this
   repository and stay with the reviewer until tuning is closed.

## Shared-author roster: visual findings and next tests

[Separate roster trial](https://github.com/nsb1014/globberator/pull/66#issuecomment-7914039230)
at `1dd7abd`: one author built 12 assets in sequence and exported 39 requested
clips. This is useful for reviewing a game roster's cohesion and spotting
repeated modeling or motion problems. It does not isolate the effect of reuse
on quality or cost. Playback parity is not a motion-quality verdict. The notes
below came from inspecting the shipped GLBs and real-time previews; the
specialist review is separate and these findings do not change any score.

- **Spider walk: bend direction first.** In the rest pose the legs arch outward.
  In side-view walk playback, the middle legs can appear nearly upright and the
  front legs sweep together, making the stride look like paddling. Compare
  matched side and three-quarter poses with the joint chains overlaid to see
  whether the gait is rotating the bend plane or the skin is distorting around
  it. On a copy, improve outward leg arches and the foot reach/tuck while
  preserving eight distinct foot plants. The [previous clearance finding](https://github.com/nsb1014/globberator/pull/66#issuecomment-7918420173)
  is separate: the underside reached about 2.4 mm below the floor and counted
  as an extra region. Fixing belly clearance alone would not fix the stride.
- **Frog hop and landing: separate pose from skinning.** Around 0.38 s into the
  hop, the hind-leg silhouette stretches into a broad shape that appears
  fused to the body instead of unfolding clearly at the knee and ankle. The
  landing view does not clearly show the forefeet reaching to catch the body
  before the crouch. Check joints and skin weights at extension and first
  contact; do not infer the root cause from a side view alone. Preserve a
  readable folded pose, a clear hind-leg push and an observable catch and
  compression on landing.
- **Repeated rear bulge: address the engine default, not twelve recipes.**
  The protrusion is visible at rest on several assets, notably the frog and
  spider, with a related lump near some tail roots. These recipes use
  `spine_body`. The default [end cap](https://github.com/nsb1014/globberator/blob/1dd7abd/rust/crates/gb-parts/src/body.rs)
  extends a rounded section beyond the terminal ring using that ring's radii,
  without matching the taper into the ring. This is a source-backed candidate
  for the repeated bump, not yet a confirmed cause on every asset. Test an
  engine-level cap that continues the local taper, using the **unchanged**
  frog, spider and horse recipes and matched rest views. Include an uncovered
  end and a tail join; check for a continuous silhouette, no flat cut or open
  seam, and unchanged tail attachment and clip playback. Use a baseline
  control before considering a default change. Do not disable caps globally
  or patch the roster recipes individually to mask the default.

Keep the original roster exports untouched. In specialist review, record
natural motion and shared style separately; after the first impressions,
try one grounded and one non-grounded motion-only adjustment on copies.
Record the control used, time to a usable result and one preserved constraint.
An adjustment is evidence about editability, not a replacement for a first
export or approval to begin Phase 9.

## Reduced-scope closeout evidence

The [roadmap amendment](https://github.com/nsb1014/globberator/blob/27501da11e89e76940c05af71981a1e3908a9c4c/docs/construction-roadmap.md#phase-8)
allows closeout on harness, pilot and independently reviewed roster evidence.
The blind review, brief comparison and edit probes are recorded below.
Explicit clearance remains pending. Phase 9 remains held.

The [shared-author run record](https://github.com/nsb1014/globberator/pull/66#issuecomment-7914039230)
covers every row: Globberator `1dd7abd`, Rust 1.100.1, one
`gpt-6.3-astra` Medium author session, and Three.js r180 playback.
No human hand-fitting or per-creature engine changes were reported. The
author's sealed `run.json` records report the cross-brief reuse shown here
and no assistance on any row. This was not independent authoring.
All 12 rigged exports and 39 requested clip names were delivered, but no
case met all requirements or verification items. No holdouts ran.

| Brief | Cross-brief reuse reported | Build / export scorer | Main unresolved findings | Frozen first run |
| --- | --- | --- | --- | --- |
| Cat | None | Fail / fail | Planted-contact gate; stalk stays too high; scapular slide unverified | Unavailable (interrupted) |
| Elephant | Cat leg layout | Fail / fail | 5 vs 4 contact regions and floor penetration; feeding tip stops short of mouth | Not scored |
| Horse | Cat legs and pinnae | Pass / blocked | Exact canter three-beat timing unverified; limited tail/neck follow-through | Not scored |
| Frog | None | Fail / fail | 5 vs 4 contact regions plus plant and floor gates; stretched hind legs and no clear forefoot catch | Not scored |
| Crocodile | Frog sprawled chains | Fail / fail | 6 vs 4 contact regions plus plant and floor gates; tail dips in walk and jumps at sweep seam | Unavailable (interrupted) |
| Snake | Crocodile sweep timing | Pass / blocked | In-place slither; lateral wave not established by side view | Not scored |
| Bat | Cat ear geometry | Fail / fail | Floor gate; rigid wingbeat and fold membrane deformation | Unavailable (interrupted) |
| Octopus | Crocodile delayed sweep | Fail / fail | Floor gate; in-place crawl and independent arm motion not verified | Not scored |
| Spider | None | Pass / fail | 9 vs 8 support regions including underside; walk leg angles break; paths not verified from side | Not scored |
| Mantis | Spider arched legs | Fail / blocked | Detached-geometry build gate; stiff walking and strike lacks torso follow-through | Not scored |
| Jellyfish | Octopus arm chains | Fail / fail | Floor and planted-contact gates; subtle pulse, radial symmetry not established by side view | Not scored |
| Fictional six-legged dragon | Cat legs, spider timing, bat wing web | Fail / blocked | Folding-web deformation; wing-open never reaches readable span | Not scored |

No durable frozen result exists for any row. The interrupted launches are
not model failures. Build and scorer statuses above describe the original roster, not
the edits below. Side-view findings are not a substitute for world-space
contact, top-view wave, or 3D clearance verification.

### Independent review and editability

- [Blind playback review](https://github.com/nsb1014/globberator/pull/66#issuecomment-7924579832):
  all 12 were recognizable; the reviewer found the clay style mostly
  cohesive, with the mantis an outlier. Motion quality was uneven, notably
  frog hop, spider walk, crocodile tail and dragon wing fold. The reviewer
  independently noted the repeated rear cap bulge. The cap's root cause
  still needs the unchanged-recipe A/B test; do not patch assets individually.
- [Brief-by-brief review after reveal](https://github.com/nsb1014/globberator/pull/66#issuecomment-7924629310)
  separates visible defects from requirements the side camera did not
  establish. The original visual observations and scores stayed unchanged.
- [Two motion-only probes](https://github.com/nsb1014/globberator/pull/66#issuecomment-7924979774)
  on copies at `1dd7abd`, with 73 s of setup logged separately. The reviewer
  reports matched frame strips and preserves the original checksums:
  - Horse `canter`: a chained pitch/yaw tail overlay gave visible
    follow-through in 99.1 s to first usable preview. Hoof stance windows
    and measured drift were unchanged; floor and loop checks passed. No
    neck, gait or rig edit was needed for this probe.
  - Jellyfish `pulse`: eight additive waves improved tentacle lag in 125.3 s
    to first usable preview. Rim joins remained connected across all three
    LODs and the measured loop-seam vertex gap was about 1 micrometre.
    The unrelated original `idle` floor failure remains. No rig rebuild or
    edit to the 137 original tracks was needed.

The probes demonstrate two bounded edits, not general repairability. The
first workflow friction to fix is silent mutation of the wrong field when
a literal dot appears in an overlay key. Prefer tools that target literal
keys and show the exact edited path, then test grouped timing/amplitude and
radial-axis controls on more than one morphology. Keep the original asset
defects, deferred capabilities and support claims separate from this
closeout.

## What this does not claim

- No valid frozen baseline, success rate or support matrix exists. Neither the
  interrupted launch nor the shared-author trial fills that gap.
- The frozen support protocol and action gates were checked on controlled
  fixtures. Separate shared-roster diagnostics exposed additional failure modes
  without changing the lock. The GLB gates leave out geometry and joint limits
  that need the agent's recipe.
- The pilots use one host, one library part, one local part and one reference
  built from the engine itself.
- The deferrals recorded in the roadmap carry over: the 1 cm clearance
  symmetry is deferred and not met, and sliding attachments, patch loads,
  authored root-hinge limits and the LOD recheck for authored branches
  remain unsupported.
- Phase 9 needs its own clearance.
