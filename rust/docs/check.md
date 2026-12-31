# Choose which checks to run

`globberator check RECIPE --only ground,overlap --clips walk`. Plain check requests all ordinary checks; plain keep none. See `globberator help check`.

Temporary results: newest 8 finished + past hour; later success may collect older/stopped untouched 1 day. `--out` folders retained.

| Check | Scope / requirements |
|---|---|
| clips | Expected clips, endpoints, joint limits |
| ground | Planted foot drift/sink, skin above floor, holds |
| pieces | Missing/loose/torn parts all LODs, required anatomy/connections |
| overlap | Part/floor overlap, declared touch/folds |
| stretch | Strain, declared stretch/compression |
| bend | Isolated joint range |

Ordinary overlap (usually slowest; scales with clip length): exported newly buried skin via [touch](touch.md), LOD0 keys incl one-shot final (no extra persistence), loop seam once; lower LODs at LOD0 peaks only. Depth = deepest new burial; warning ≥5% height or shallower sustained/held-final with sufficient rest area, or excess declared depth. [Intent](touch.md#say-what-is-meant)/firm skin holds exclude allowed contact. Missing touch/rest intersection: motion touch. Coverage/actual witnesses ≠ unsampled clearance. Dense strain/floor advisory/declared separated-ray fold samplers unchanged; exported overlap replaces ordinary ray warnings.

Printed `flags`: overlap once, worst first; saved report full events/witnesses. Repeated nonblocking velocity seams: printed `behavior.worst` exact strongest; `occurrenceColumns` bone, value (4 significant digits), varying time/frame in `occurrences`; exact rows/thresholds `report.gates.behavior.clips.*.findings`. `observationsInReport` labels omitted/condensed observations incl proportions unless required; `anatomy validate RECIPE` full proportions.

Build authored connections only; pieces adds implied/wholly buried. `connectionCoverage/buriedCoverage` null ≠ clearance. `connections.pass` measured authored incl membrane rails only; implied advisory. Timings `connections/buried`, `connectionInputs` seal, `assemble/lod` incl sub-timings, `other` remainder.

Build+validate always; requirements only selected diagnostic. Overlap/stretch/bend chiefly advisory, declared limits can fail. Endpoints ≠ smooth playback.

## Results that still stand

`.globberator/checks` shared check/keep, cached requested results reused; delivery none. Same input: check builds, keep reuses export. Clip edit: clips/ground/pieces + that clip's overlap/stretch if skin unchanged. Intent edit: that clip's overlap + changed inputs. Shape/rig/engine: all. `check --list` no build; recipe --list temporary build/cache lookup, no missing checks; `--fresh` reruns.

`pass:null` incomplete; any measured failure false. `gates.complete` applicable selectable results only. No clips: overlap/stretch inapplicable. Declared limit omitted clip/sampler: not tested, null unless another fails; against compares rest, `changes.untestedRules`. `motion.include` excluded outside version; --clips/--no-anim omissions unmeasured don't cancel built-clip pass; removed clips not cleared. Partial baseline refused regardless verdict; incomplete new results `changes.notCompared`. `rebuild`: explicit engine build-twice comparison.
