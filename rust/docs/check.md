# Choose which checks to run

`check` exports and validates a recipe; selectable diagnostics are optional unless requested by plain `check RECIPE` (all ordinary checks).

```sh
globberator check RECIPE --only ground,overlap --clips walk
```

`--out DIR` retains files. Otherwise temporary results retain the newest eight finished checks and all from the past hour; later successes may collect older results and stopped checks untouched for a day. Named folders are never collected.

| Check | Measures |
| --- | --- |
| `clips` | Expected clips, loop endpoints, joint limits |
| `ground` | Planted feet, skin above floor, holds |
| `pieces` | Missing, loose or torn parts at all LODs; required anatomy/connections |
| `overlap` | Part/floor overlap; declared touch/folds |
| `stretch` | Stretch, pinch/fold; declared stretch/compression |
| `bend` | Each joint alone through its range |

`overlap` is usually slowest (clip length). Ordinary overlap uses [motion touch](touch.md)'s exported geometry: newly buried skin at LOD0 keys (including one-shot final pose without extra persistence; loop seam counted once), then lower LODs only at LOD0 peaks. Coverage and saved report identify samples, not clearance at other times/LODs or existing rest intersections.

Depth is the deepest newly buried place: warning at 5% body height, or shallower sustained/held-final overlap with enough rest area, or excess declared depth. [motion.touches](touch.md#say-what-is-meant) sets intended press; firm skin holds count as rest contact. Contact within depth is excluded; missing touch and rest intersection need `motion touch GAME.glb --recipe RECIPE --lod all` (optionally named pairs).

Stretch, below-floor advisory and declared separated-ray folds retain dense samplers. Exported ordinary overlap can remove old ray warnings or add real buried-skin warnings. Printed `flags` show overlap once, worst first; coverage/event counts remain; saved `report` contains full events/witnesses. Repeated nonblocking velocity-seam warnings in printed `behavior`: `worst` is exact strongest; `occurrenceColumns` names bone, value (4 significant digits), varying time/frame in `occurrences`. Full rows/thresholds: `report.gates.behavior.clips.*.findings`. Other warnings/failures/coverage stay visible. `observationsInReport` names condensed/omitted observations (including rest proportions unless required anatomy); `anatomy validate RECIPE` gives full proportions.

Build measures authored connections only; `pieces` measures implied connections and wholly buried pieces. `connectionCoverage`/`buriedCoverage` tell if run; null ≠ clearance. Saved `connections.pass` covers measured authored connections (including membrane rails), not broad clearance. Implied faults are advisory. Timings: `connections`, `buried`; `connectionInputs` seals deferred-review inputs; `assemble`/`lod` include sub-timings; `other` is remaining build time.

Requirements run only with their diagnostic (table above). Build observations aren't completed review. Matching loop endpoints don't certify smooth playback. Overlap/stretch/bend mostly advisory; declared limits can fail. `try` skips checks.

## Results that still stand

`check` and `keep` share cached requested results in `.globberator/checks`; delivery runs nothing, plain keep runs none.

| Changed | Runs again |
| --- | --- |
| Nothing | Cached requested results reused; check builds export, keep uses saved file |
| One clip | clips, ground, pieces; overlap/stretch for that clip if skin unchanged |
| Contact intent in one clip | overlap for that clip and other changed inputs |
| Shape, rig or engine | Everything |

- `globberator check --list` lists checks without building. `globberator check RECIPE --list` builds temporary export to find cached results; runs no missing diagnostics. `--fresh` reruns.
- `pass:null`: some checks not run; failed measured check makes it false. `gates.complete` covers applicable selectable results, not visual review.
- With no built clips, overlap/stretch not applicable. Authored limits with omitted clip/sampler: `not tested`, `pass:null` unless other failure; `--against` compares rest, `changes.untestedRules` names them.
- `motion.include` exclusions are outside version; `--clips`/`--no-anim` omissions unmeasured, don't cancel built-clip pass. Removed clips aren't cleared findings.
- Partial check can't be baseline for `--against`, whether passed or failed; missing new results give `changes.notCompared`.

`rebuild` builds twice and compares files (engine test, explicit only).
