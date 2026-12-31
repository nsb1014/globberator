# Choose which checks to run

`globberator check RECIPE --only ground,overlap --clips walk`. Plain `check` requests all ordinary checks. Plain `keep` requests none. See `globberator help check`.

The newest eight finished temporary results and all results from the past hour are retained. A later success may collect older results and stopped checks untouched for a day. Folders named with `--out` are retained.

| Check | Measures |
|---|---|
| `clips` | Expected clips, loop endpoints and joint limits. |
| `ground` | Planted foot drift and sink, skin above the floor and holds. |
| `pieces` | Missing, loose or torn parts at all detail levels, required anatomy and connections. |
| `overlap` | Part and floor overlap, declared touch and folds. |
| `stretch` | Strain, declared stretch and compression. |
| `bend` | Each joint's range in isolation. |

Ordinary overlap is usually slowest; its cost grows with clip length. It uses exported [contact geometry](touch.md) for newly buried skin at LOD0 keys, including the final one-shot pose without extra duration. It counts a loop's seam once. It measures lower detail levels only at LOD0 peaks. The depth is the deepest new burial. A warning starts at 5% of body height, or at a shallower sustained or held-final overlap with enough rest area, or when declared depth is exceeded. [Intent](touch.md#say-what-is-meant) and firm skin holds exclude permitted contact. To measure missing touch or rest intersection, use `motion touch`. Sample coverage and witnesses do not establish clearance elsewhere. Strain, floor advisory and declared separated-ray folds still use dense samplers. Ordinary overlap now uses exported geometry rather than rays.

Printed `flags` list overlap once, worst first. The saved report keeps all events and witnesses. For repeated nonblocking velocity seam findings, printed `behavior.worst` is the exact strongest row. `occurrenceColumns` names the bone, value (four significant digits) and varying time or frame in `occurrences`. Exact rows and thresholds are in `report.gates.behavior.clips.*.findings`. `observationsInReport` labels condensed or omitted observations, including proportions unless required. `anatomy validate RECIPE` gives full proportions.

Build measures authored connections only. `pieces` adds implied connections and wholly buried pieces. Null `connectionCoverage` or `buriedCoverage` is not clearance. `connections.pass` covers only measured authored connections, including membrane rails. Implied faults are advisory. Timings: `connections` and `buried` are measurement costs; `connectionInputs` seals inputs; `assemble` and `lod` include their individual timings; `other` is the remainder.

Build and validation always run. Requirements are tested only by the selected diagnostic. Overlap, stretch and bend are mainly advisory; declared limits can fail. Matching endpoints do not prove smooth playback.

## Results that still stand

Check and keep share `.globberator/checks` and reuse cached requested results. Delivery runs nothing.

- Same input: check builds; keep reuses the export.
- Clip edit: clips, ground and pieces rerun, plus overlap and stretch for that clip if the skin is unchanged.
- Contact intent edit: overlap for that clip, plus other checks with changed inputs.
- Shape, rig or engine edit: all rerun.

`check --list` builds nothing. With a recipe, `--list` temporarily builds and looks up cached results without running missing checks. `--fresh` reruns checks.

`pass:null` means incomplete. A measured failure makes it false. `gates.complete` covers applicable selectable checks only. Without clips, overlap and stretch are inapplicable. A declared limit with an omitted clip or sampler is not tested: pass is null unless another check fails. `--against` still compares the rest; see `changes.untestedRules`. Clips excluded by `motion.include` are outside the version. Clips omitted by `--clips` or `--no-anim` are unmeasured and do not cancel the pass of built clips. Removed clips are not cleared findings. A partial baseline is refused regardless of its verdict; incomplete new results give `changes.notCompared`. `rebuild` explicitly builds twice to compare the engine's output.
