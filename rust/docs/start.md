# Build a creature

`globberator COMMAND` in these guides is `python3 pf.py rust COMMAND` in a checkout. Run
`globberator help` for every command, and `globberator guide TOPIC` for how to do
one thing. A link to `rows.md` in a guide is the topic `rows`.

The work is the silhouette and form in plain clay, the rig, and natural motion.
Leave fur and fine surface detail for the optional [Blender step](blender.md), unless
it shapes the outline. Keep recipes, tries and exports in a folder of your
project made for this run, outside its versioned source.

## The loop

1. **Understand the target.** Take the silhouette, stance, movement and wanted
   actions from the brief and references. Say what you had to infer.
2. **Research the hard part first,** such as a wing that folds. Find how the real
   thing works and how animators or modelers build it. Save the sources, the few
   rules that matter and a test for each rule with your work. If a recipe can't
   express a rule, say so. Don't hide it with pose adjustments.
   For a movement, say what the animal is doing, what carries its weight and what pushes it, and
   when each changes. Walking over level ice and hauling out of the water are different actions.
3. **Block out.** Start from the minimal body and build the target's own anatomy:

   ```sh
   globberator new --out base.json --template blank
   globberator try base.json ops.json --views side,front
   ```

   `ops.json` holds the edit. `try` draws the result once, runs no checks and saves
   the edited recipe for the next `try`. See `try`. If you edit the recipe file
   yourself in a terminal, `try base.json --watch` stays open and redraws on every
   save. When you want to see how a technique is written, `describe --examples`
   lists a few small worked edits.
4. **Compare with the reference** from its own angle and one other. Fix the
   proportions before adding detail. See `reference-measure` and `anatomy`.
5. **Check the skeleton before animating.** Bend the joints to their limits. See
   `rig-workflow`.
6. **Animate.** Block the key poses with `rig pose` or a few keys first: which limb bears
   weight, where it pivots and when it lets go. Then add the parts between, and soft skin last. If a
   movement looks wrong, look at the joints without the skin (see `rig-pose`) before you add more.
   Watch the clips at normal speed. Passing `check` doesn't mean that they look natural.
7. **Keep the versions worth checking** with `globberator keep`, and go on editing
   while the checks run. See `keep`.
8. **Stop when it is done.** Keep looking and fixing until nothing you can still
   improve matters to the brief. Then run every check on that version and deliver
   that file. See `review`.

To continue an existing creature or make a variant, start from its recipe. Use an
earlier render as a design reference only when the user picks it.

## Find the right tool

| To | Topic |
| --- | --- |
| Design from a text brief, with a worked example | `designing-a-creature` |
| Bend or roll the trunk, or make its sides differ | `trunk-frames` |
| Give a thigh, a shoulder or a paddle its real shape, or stop its skin tearing as it swings | `limb-shape` |
| Blend a limb or part into the body, or let it slide | `rig-controls` |
| Add feet, hands, claws or a hinged piece | `tips-and-hinges` |
| Add scales, plates, spines or feathers | `rows` |
| Add a wing skin, a web, a muscle or another mass | `volumes-and-membranes` |
| Cut ridges, grooves or a scar into the surface | `sculpting` |
| Use a model made elsewhere | `import` |
| Add joints that branch | `skeleton` |
| Keep a hand or foot on something | `holds` |
| Write a gait, or tune a walk, gallop or fin stroke | `gaits`, `walks` |
| Write a movement as a few named moves | `motion-ops` |
| Let a limb press into soft skin, or fix skin a pose spoils | `soft`, `mend` |
| Move single bones | `motion-controls` |
| Fold, raise or curl many bones from one value | `drivers` |
| Fill a pouch, move a face or flex a muscle | `shapes` |
| Rest a belly or a flank on the ground | `pads` |
| Reuse a part on several creatures in a project | `presets` |
| Finish in Blender, which needs a checkout | `blender` |

## Edit without breaking what is attached

- Find a part's UID with `globberator describe RECIPE`, and draw it alone with
  `--views part:UID`.
- Keep the UID when you revise a part. Whatever is attached to it follows.
- Test one side of a pair at rest and at its extremes before you mirror it.
- For a trait several creatures share, save a local part. Each creature may
  reshape its copy.
