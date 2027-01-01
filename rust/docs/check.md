# Choose which checks to run

`check` exports a recipe and looks for problems. While you work, ask only the
questions your edit raises:

```sh
globberator check RECIPE --only ground,overlap --clips walk
```

Use `--out DIR` to keep a recipe check's files. Without it, each check returns
its own temporary result. The newest eight finished checks and all results
from the last hour stay available; a later successful check may clean up older
ones and stopped checks untouched for a day. Named output folders aren't collected.

| Check | Asks | Worth running after |
| --- | --- | --- |
| `clips` | Are the expected clips there, do loop endpoints match, and do joints stay in their limits? | A motion edit |
| `ground` | Do planted feet stay put, and does skin stay above the floor? | A gait, leg or foot edit |
| `pieces` | Is anything missing, loose or torn off, at every detail level? | Adding or moving parts |
| `overlap` | Do body parts pass through each other or the floor? | A motion edit, or a bulkier shape |
| `stretch` | Does skin stretch, pinch or fold? | A motion or skin edit |
| `bend` | Does each joint bend well alone, through its whole range? | A shape or joint edit |

`overlap` is usually the slowest, and its cost grows with the length of the clips.
Ordinary overlap measures newly buried skin on the **exported GLB**, using
the same contact geometry as [motion touch](touch.md). It looks at LOD0's
animation keys, then at the worst LOD0 moments on lower detail levels. It
includes the final pose of a one-shot (not an extra persistence interval);
a loop's duplicate seam is not counted twice. Lower levels are not scanned
over their whole clips. The coverage line and saved report identify exactly
what was sampled; they do not establish clearance between moments, on lower
levels outside those peaks, or for skin already intersecting at rest.

The depth is the deepest newly buried place, with a warning from 5% of body
height, or shallower sustained/held-final overlap with enough affected rest
area. Declared contact exceeding its permitted depth also warns. Use
[motion.touches](touch.md#say-what-is-meant) to say that two parts are meant
to press together, and how much. Firm skin holds count as rest contact.
Within declared depth there is no ordinary overlap finding. An intended
touch that fails to happen, or a rest intersection, can still be examined
with motion touch. For a named pair or a full scan at every exported level,
use `motion touch GAME.glb --recipe RECIPE --lod all`.

Stretch summaries, below-floor advisory findings and specifically declared
separated-ray fold limits retain their dense samplers. Ordinary overlap now
uses exported contact, so some old ray-based warnings disappear and genuine
buried skin can gain warnings. The saved report keeps the actual witnesses for each implicated detail level.
The printed result gives the requested outcome, full report path and actionable
findings worst first. When many findings exist, it shows the worst and at least
one per failed gate; every exact measurement, finding, occurrence, coverage and
witness remains in the report. Open the report for detailed measurements.
Ordinary build measures authored connections only. Implied connections and pieces buried entirely inside other skin are measured when `pieces` is selected. `connectionCoverage` and `buriedCoverage` say whether they ran; `null` is not a clear result. The saved `connections.pass` refers only to measured authored connections (including membrane rails), not to broad clearance. Implied faults are advisory. The `connections` and `buried` timings name their build cost; `connectionInputs` is the time to seal the inputs for deferred pieces review. `assemble` and `lod` include their detailed sub-timings, and `other` is the remaining build time.
Every explicitly selected recipe check builds and validates the export. Declared requirements are judged only by the selected diagnostic: expected clips and joint limits by clips, support and holds by ground, required anatomy and connections by pieces, declared touch and folds by overlap, and stretch/compression by stretch. Otherwise they are not run. Build observations are not a completed review. Play each loop across its seam: equal endpoints do not certify smooth playback.
`overlap`, `stretch` and `bend` primarily produce advisory quality findings; declared
limits can also fail a check. For a quick visual edit without checks, use `try`.

## Results that still stand

A cached check gives the same answer for the same input, so it isn't run twice. Results
stay in `.globberator/checks` in the project, and `check` and `keep`
share them when asked. Delivery runs nothing. Plain `check` or `check RECIPE` lists what each check asks without building or running anything. Request names with `--only`; `--only all` runs `clips,ground,pieces,overlap,stretch`. Request `bend` and `rebuild` by name when needed. `keep RECIPE` requests no checks.

| You changed | Runs again |
| --- | --- |
| Nothing | Cached requested checks are reused; recipe check builds the export, keep uses the saved file |
| One clip | `clips`, `ground` and `pieces`, and `overlap` and `stretch` for that clip if the exported skin stays the same |
| Contact intent in one clip | `overlap` for that clip (and any other checks whose input changes) |
| The shape or rig | Everything |
| The engine | Everything |

- `globberator check --list` lists available checks without building. `globberator
  check RECIPE --list` builds a temporary export to identify cached results for the
  current version; it does not run missing selectable checks. It still costs a build.
- `--fresh` runs them again.
- The saved report and compact response retain `pass`: `null` while some ordinary checks have not run, or `false` if one that ran failed.
  The saved `gates.complete` says whether all ordinary checks have a result, not
  whether the whole creature has been visually reviewed. With no built clips,
  overlap and stretch are not applicable. Authored deformation limits still
  say `not tested` for an omitted clip or missing sampler; `pass`
  is then `null`, `--against` still compares the rest, and `changes.untestedRules`
  lists them. Clips left out by `motion.include` are outside this version; clips
  left out by `--clips` or `--no-anim` are not measured and do not cancel a pass
  on the built clips. Compared builds list removed clips without calling their
  findings cleared. Optional checks measured in only one report are listed under
  `changes.uncomparedChecks`; their findings are not called new or fixed. A partial check can't be
  used with `--against`, passed or failed. For comparison, name all five ordinary
  checks to also request `bend` or `rebuild`. If the new version is the one with results
  missing, `changes.notCompared` says so.

`rebuild` builds the recipe twice and compares the files. It tests the engine, not
your creature, so it runs only when you name it. The isolated joint sweep (`bend`) is also named-only.
