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
| `clips` | Are the expected clips there, do loops close, and do joints stay in their limits? | A motion edit |
| `ground` | Do planted feet stay put, and does skin stay above the floor? | A gait, leg or foot edit |
| `pieces` | Is anything missing, loose or torn off, at every detail level? | Adding or moving parts |
| `overlap` | Do body parts pass through each other or the floor? | A motion edit, or a bulkier shape |
| `stretch` | Does skin stretch, pinch or fold? | A motion or skin edit |
| `bend` | Does each joint bend well alone, through its whole range? | A shape or joint edit |

`overlap` is usually the slowest, and its cost grows with the length of the clips.
Overlap and stretch summaries measure sampled **dense clay**, not every exported
detail level. They include the final pose of a one-shot (a loop's duplicate seam is
not counted twice); overlap duration estimates still count only the regular
interval samples. A one-shot can stay in its final pose, so qualifying area-level
clipping there warns just as persistent overlap would, without inventing any time.
The coverage line names the clips and sampled moments; the saved
report has exact times. It does not establish clearance between samples, at
independent rest intersections, or on exported lower detail levels. For a named
pair or actual exported skin, use `motion touch GLB --lod all`.
Every recipe check still builds and validates the export and reports rest/build findings
and authored invariants (such as required anatomy, declared connections and holds).
`overlap`, `stretch` and `bend` primarily produce advisory quality findings; declared
limits can also fail a check. For a quick visual edit without checks, use `try`.

## Results that still stand

A check gives the same answer for the same input, so it isn't run twice. Results
stay in `.globberator/checks` in the project, and `check` and `keep`
share them. When you deliver, only what you haven't checked yet runs.

| You changed | Runs again |
| --- | --- |
| Nothing | Cached selectable checks are reused; the export is still built |
| One clip | `clips`, `ground` and `pieces`, and `overlap` and `stretch` for that clip |
| The shape or rig | Everything |
| The engine | Everything |

- `globberator check --list` lists available checks without building. `globberator
  check RECIPE --list` builds a temporary export to identify cached results for the
  current version; it does not run missing selectable checks. It still costs a build.
- `--fresh` runs them again.
- `pass` is `null` while some checks have not run, or `false` if one that ran failed.
  `gates.complete` says whether all applicable selectable checks have a result, not
  whether the whole creature has been visually reviewed. With no built clips,
  overlap and stretch are not applicable. Authored deformation limits still
  say `not tested` for an omitted clip or missing sampler; `pass`
  is then `null`, `--against` still compares the rest, and `changes.untestedRules`
  lists them. A partial check can't be
  used with `--against`, passed or failed. If the new version is the one with results
  missing, `changes.notCompared` says so.

`rebuild` builds the recipe twice and compares the files. It tests the engine, not
your creature, so it runs only when you name it.
