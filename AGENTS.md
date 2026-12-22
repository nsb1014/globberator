# Build and animate with Globberator

Build each creature with the Rust engine in [`rust/`](rust/README.md), from a
Rust recipe up to a verified handoff. Hand off to Blender for detail work and
animation cleanup. To use a model made elsewhere, [import it](rust/docs/import.md).

Use the user's reference and intent to build a neutral-clay asset. Keep each
iteration in a run folder that you choose, for example `work/RUN`. The engine
keeps project references and presets under `.globberator/` in the project
directory. Set it with `--project DIR` or `GLOBBERATOR_PROJECT`. A previous render
serves as a design reference only when the user selects it.

## Choose a starting point

For a [new design](rust/docs/designing-a-creature.md), use the brief to
choose the silhouette, stance and movement. Start from `blank`, a minimal
spine and body, and build the target anatomy in the recipe. Reuse rig
structures and motion techniques wherever they fit. Pass `--template blank`
when scripting so the choice is explicit.

Before building a hard feature, such as a wing that folds, research how the
real thing works and how animators or modelers build it. Save the sources,
the few rules that matter and a test for each rule with the run. If a recipe
can't express a rule, log the missing ability instead of hiding it with pose
adjustments.

Use a complete recipe as the base when continuing an existing asset or making
a requested variant. The engine has no part library. `pf rust describe
--examples` has a few small worked examples. Keep test fixtures for testing.

`pf` stands for `python3 pf.py` from the active checkout. `pf rust COMMAND`
runs the engine in this checkout through Cargo, which builds it when the
source has changed. The engine needs Rust and Cargo but no Blender. The
handoff, `pf glb` and `pf ship` need Blender: run them as
`blender -b --python-exit-code 1 -P pf.py -- COMMAND` when Python lacks `bpy`.
Run `pf rust help` for every engine command. Replace uppercase placeholders
with paths or IDs for the current build.

## Start with the input you have

| Task | Start here | Done when |
| --- | --- | --- |
| New creature | Identify the reference view, defining proportions and requested actions. Flag a missing reference or inferred anatomy. Research hard features as above. Run `pf rust new --out RECIPE --template blank`, then `pf rust run init RUN --recipe RECIPE --brief TEXT`. Add `--reference IMAGE` when supplied. | The accepted candidate reads from two views and `pf rust run finish RUN` passes its gates. For animation, inspect deformation and play the expected clips after reimport. |
| Assemble limbs or swap tips | Follow [creature assembly](rust/docs/creature-assembly.md). Resolve the host and preview the paired change with its revision. | Confirm both sides, contacts and actions. Use `motion plan` and inspect the reimported GLB. |
| Edit a fitted part | Find the instance UID with `pf rust describe RECIPE`. Render it with `pf rust render RECIPE --views part:UID --out DIR`. Revise it with `pf rust apply RECIPE OPS.json --out NEXT`, keeping the UID so its children keep their host. | The revised part fits its host in the requested export. If articulation changed, exercise the affected joints. |
| Add or revise motion | Run `pf rust animations list RECIPE` and `pf rust motion plan RECIPE` to see the rig's supports and each clip's route, and bake ready studies with `pf rust animations bake`. Author gaits, typed ops, grips and clip-specific changes with [motion ops](rust/docs/motion-ops.md) or [direct bone controls](rust/docs/motion-controls.md). | The affected clip plays after reimport with the intended movement, contacts and transition or loop, and `pf rust motion audit GLB --recipe RECIPE` reports no unexpected findings. |
| Detail work or animation cleanup | Hand off with `pf rust handoff RECIPE --out DIR`. Edit a copy of the saved scene in Blender and export it with `pf ship SCENE.blend --exact`. See [the Blender stage](#finish-in-blender). | The untouched baseline verified before editing. The edited export keeps the rig and clip list, and only the intended surfaces and keys changed. |
| Add scales, plates, spines or feathers | Write one `plate` and a `row` in the recipe. See [thin pieces and rows](rust/docs/rows.md). | A close-up shows every piece seated, and `check` finds none detached or buried. |
| Fold, curl or raise many joints together | Write one [driver](rust/docs/drivers.md) and animate its value. | Renders at 0, 0.5 and 1 show the right shape, both sides match, and nothing passes into the body. |
| Fill a pouch, change a face or flex a muscle | Write a [shape](rust/docs/shapes.md) and animate its value, directly or from a driver. | Renders at 0, 0.5 and 1 read correctly from two views, with no flat patch or steep edge around the change. |
| Use an outside model | Run `pf rust import FILE.glb --out SHAPE.json`, then attach it like any other shape. See [model import](rust/docs/import.md). | The model reads correctly on its host from two views. Report what the import left behind, such as its rig, clips and materials. |

For a standard animated creature GLB, list the expected clips before building.
Include idle, characteristic locomotion at supported speeds, feeding where
applicable, and actions suited to the brief and anatomy. A feeding sequence
follows how food reaches the mouth, including transfer from a grasping
appendage when needed. Static assets and single-action studies can have a
narrower scope.

Before authoring each action, save the motion sources, supported expectations
and unknowns with the run. Choose [output tests](tests/README.md#checking-a-finished-asset)
for defining landmarks, contacts, moving surfaces and deliberate shape changes.
Use motion references to establish joint direction, timing and range under
load and during recovery. Keep adapted tests and tolerances with the build.
[From observations to an animated asset](rust/docs/research.md) shows how to
turn references into controls.

## Check the blockout

Before building, measure a few visible spans that define the target's
proportions. Use identifiable endpoints and express each span as a ratio to a
stable dimension visible in the same view. Treat hidden dimensions as
estimates. [Measure the reference](rust/docs/reference-measure.md) with
`pf rust reference measure --spec SPEC.json` and record required ratios as
[anatomy checks](rust/docs/anatomy.md) in the recipe.

Block out the body and limbs against those landmarks with
`pf rust apply RECIPE OPS.json --out NEXT.json`. To bend the trunk sideways,
roll it or give each side its own extent, use a version 2 recipe
([trunk frames](rust/docs/trunk-frames.md)); `pf rust migrate RECIPE --to 2
--out NEW.json` converts an existing one. Before detailing the rig,
render the reference angle and a complementary view. For a side reference, for
example, use `pf rust render RECIPE --views side,front --out BLOCKOUT_DIR`.
Check the silhouette in the matched view and the spacing and orientation in
the other. Run `pf rust anatomy validate RECIPE --views side,front,top` to
compare the profiles and proportions. Ask which features make the
creature recognisable in plain clay. Revise any inherited features that
work against the brief. When revising an existing asset, focus this check
on the changed feature and its host.

Build and check the skeleton before motion. Follow the [rig workflow](rust/docs/rig-workflow.md):
`pf rust rig inspect` to map joints, limits and skin ownership, `rig fit` from
measured landmarks, and `rig edit` to move joints or pivots. In a version 2
recipe, author branched or station-bound joints with limits as
[joint trees](rust/docs/skeleton.md), and check limits and reach targets with
`pf rust rig reach RECIPE --spec SPEC.json`.

## Fit each feature

Build features in the recipe by default. When several creatures in a project
share a trait, reuse a local part.

- **Build in the recipe.** Author the limb chain or shape, choose how it meets
  the body with [surface controls](rust/docs/rig-controls.md), and give it
  [tips and hinged pieces](rust/docs/tips-and-hinges.md). Locate a mount with
  `pf rust surface RECIPE X Y Z` and attach the shape with
  `pf rust attach RECIPE SHAPE.json --u U --theta THETA --out NEXT.json`. For a
  limb tip, use `--on-limb LIMB_UID`. To mount on another part, use
  `--on PART_UID`.
- **Revise an instance** by keeping its UID so attached features follow.
- **Reuse a local part** for a set of similar models or a game with a shared
  trait. Save it from a finished recipe as a [preset](rust/docs/presets.md) once
  a second model needs it. Note what must stay the same and what can vary. Each
  model may reshape its copy.
- **Sculpt the clay** for local surface form that no part control reaches,
  such as ridges, grooves, recessed orbits or a one-sided scar. Add a
  version 2 [sculpt stack](rust/docs/sculpting.md), protect membranes and
  neighbours, and review it with `pf rust sculpt preview RECIPE --out DIR`.
  Leave detail under two voxels to the Blender stage.

After fitting, render the assembled asset in the reference pose and view.
Remeasure the same ratios using the same endpoints and correct visible
proportion errors. Inspect the joins from the complementary view for the
intended continuity or separation.

For independent motion, exercise one mounted joint at rest and at its extremes
with [`pf rust rig pose`](rust/docs/rig-pose.md) before mirroring or adding
clips. `pf rust rom RECIPE --out DIR` bends, side-bends and twists every joint
alone. Check that the intended surface moves relative to its parent and stays
attached.

## Edit quickly

While shaping or animating, use [`pf rust try RECIPE OPS.json`](rust/docs/try.md)
to see each edit in seconds, or `pf rust try RECIPE --watch` to
redraw on every save. It runs no checks. Judge small forms with `--fine`.

When an edit is worth keeping, run [`pf rust keep RECIPE --note TEXT`](rust/docs/keep.md).
It checks that version in the background while you go on editing. Read
`pf rust kept RECIPE` before you call anything checked: a newer edit is unchecked
until it is kept too. Use `--override` on a failed check only when the user
decides to accept the failure. Record a run candidate for a version you want
reviewed against the brief.

## Review the fitted asset

Record each iteration as a candidate:
`pf rust run candidate RUN RECIPE --note "what changed and why" --ref-view side`.
Add `--rig-only` while the rig is still changing. Each candidate keeps its
recipe, renders and report. When the brief has orthographic reference views,
list them in a [reference manifest](rust/docs/reference-compare.md), lock it
with `run init RUN --references MANIFEST.json` and hold one view out. Each
candidate is then compared with every view: silhouettes, regions, landmarks
and gaps. A held-out view that regresses blocks acceptance. Add the reference-matched angle and close-ups
needed to judge defining features with `--views`. Check animated deformation
and clipping with [`pf rust inspect RECIPE --clips a,b --out DIR`](rust/docs/inspect.md).
The delivery gate checks the full surface of every exported game LOD in
grounded clips, not just the foot markers. Inspect the reported clip, time,
LOD, and depth if it fails. Declare intended deformation only for the specific
bone, region, and action you reviewed; it stays visible in the report and
does not waive ground clearance.

For substantial shape or motion work, use an independent vision reviewer when
available. Supply the intent, references and current views or playback, and
ask which feature, view or frame supports each finding. Otherwise inspect the
renders directly.

Check findings against the reference, fix significant mismatches and record a
new candidate. After inspecting the current candidate, run
`pf rust run accept RUN --note "what you inspected"`, or `pf rust run reject RUN
--note TEXT` to return to the last accepted one. Record unresolved findings.

## Export what was requested

| Deliverable | Command |
| --- | --- |
| Reviewed delivery: game GLB, gates, review MP4 and contact sheet | `pf rust run finish RUN`. The MP4 needs ffmpeg. |
| Game GLB with detail levels | `pf rust build RECIPE --out DIR`. Add `--lods`, `--texture`, `--clips` or `--root-motion` as requested. |
| Static model | `pf rust build RECIPE --no-anim --out DIR` |
| Gate check of a recipe | `pf rust check RECIPE --out DIR`. Inspect the JSON `pass` field. |
| Check of a GLB without its recipe | `pf rust check --glb FILE.glb --clips a,b`. Read `findings` and `skipped` as well as `pass`. See [checking a GLB](rust/docs/check-glb.md). |
| Editable Blender rig | `pf rust handoff RECIPE --out DIR`. Add `--check-rig GAME.glb` to compare it with a game export. |

Select motion studies marked `ready`. Compare the built clip list with the
expected behaviors. Author missing actions with direct bone controls, and
preserve the baseline clips when adding custom motion.

## Finish in Blender

The handoff builds a dense single-mesh GLB, opens it as a Blender scene, saves
`DIR/edit/creature.blend`, re-exports the untouched scene and compares it with
the source. See the [handoff guide](docs/local-handoff.md) and
[GLB import](docs/glb-import.md) for what is checked.

1. Run `pf glb verify DIR/edit` before editing. Work in a copy of the saved
   scene.
2. Sculpt surface detail or clean up the baked clips. Keep one strip per clip
   track, with the action named after the track, and no drivers on the
   armature.
3. For additive controls use `pf rust handoff RECIPE --out DIR --controls`.
   Edit the clip actions in `DIR/controls.blend`. Save the edits in a copy.
   Run `pf rust bake-controls EDITED.blend --out BAKED.blend` and ship
   `BAKED.blend`. For direct edits on the original deform bones, ship the
   edited scene directly. Use `pf ship SCENE.blend --exact --out EXPORT`.
4. Compare with `pf glb compare DIR/edit/source/creature.glb EXPORT/SCENE.glb`.
   Expect differences only in the edited surfaces or clips. Inspect each
   reported difference against the intended change.

Blender edits don't update the Rust recipe, the game detail levels or baked
textures. When a delivery needs both, flag which files carry the Blender work.

## Check the delivered output

Use the completion condition for the current task. For a local edit, inspect
the changed feature on its host in the export. For an animated delivery, apply
the relevant checks below.

1. Open the exact deliverables in a clean session. Verify the requested parts,
   attachments and clay material. For an animated GLB, compare the imported
   clip names with the expected list and play each expected clip. For video,
   decode the final edit and inspect its frames.
2. Compare the rest pose and extreme poses at the same scale from side and
   oblique views. Inspect the silhouette, defining proportions, joint
   thickness and both sides of continuous joins. Check for gaps, pinching or
   detached details on the deformed mesh, accounting for intended openings and
   articulated plates.
3. Sample contact changes, maximum bends, clip endpoints and poses between
   keys. Check bend direction, body height, recovery clearance and planted
   surface drift in world space. For independent motion, track a weighted
   point relative to its parent. Watch loops and transitions at normal speed,
   accounting for intended root travel.
4. Identify each failure by artifact, action, frame and view. Fix and repeat
   affected checks, then report any unresolved behavior or missing evidence
   with the deliverables.
