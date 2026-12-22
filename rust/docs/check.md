# Choose which checks to run

`check` exports a recipe and looks for problems. While you work, ask only the
questions your edit raises:

```sh
globberator check RECIPE --only ground,overlap --clips walk
```

| Check | Asks | Worth running after |
| --- | --- | --- |
| `clips` | Are the expected clips there, do loops close, and do joints stay in their limits? | A motion edit |
| `ground` | Do planted feet stay put, and does skin stay above the floor? | A gait, leg or foot edit |
| `pieces` | Is anything missing, loose or torn off, at every detail level? | Adding or moving parts |
| `overlap` | Do body parts pass through each other or the floor? | A motion edit, or a bulkier shape |
| `stretch` | Does skin stretch, pinch or fold? | A motion or skin edit |
| `bend` | Does each joint bend well alone, through its whole range? | A shape or joint edit |

`overlap` is usually the slowest, and its cost grows with the length of the clips.
Whether the file is valid is always checked. So are the findings that come free with
a build, such as hidden pieces and layers that cut.

## Results that still stand

A check gives the same answer for the same input, so it isn't run twice. Results
stay in `.globberator/checks` in the project, and `check`, `keep` and `run finish`
share them. When you deliver, only what you haven't checked yet runs.

| You changed | Runs again |
| --- | --- |
| Nothing | Nothing |
| One clip | `clips`, `ground` and `pieces`, and `overlap` and `stretch` for that clip |
| The shape or rig | Everything |
| The engine | Everything |

- `globberator check RECIPE --list` shows which checks already have a result for
  this version, and runs none.
- `--fresh` runs them again.
- `pass` is `null` while some checks have not run, or `false` if one that ran failed.
  `gates.complete` says whether all of them have a result. A partial check can't be
  used with `--against`, passed or failed. If the new version is the one with results
  missing, `changes.notCompared` says so.

`rebuild` builds the recipe twice and compares the files. It tests the engine, not
your creature, so it runs only when you name it.
