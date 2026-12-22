# Build a creature

`globberator COMMAND` below is `python3 pf.py rust COMMAND` in a checkout. Run
`globberator help` for every command, and `globberator guide TOPIC` for how to do
one thing. A link to `rows.md` in a guide is the topic `rows`.

## The loop

1. **Understand the target.** Take the silhouette, stance, movement and wanted
   actions from the brief and references. Say what you had to infer.
2. **Research the hard part first,** such as a wing that folds. Find how the real
   thing works and how animators or modelers build it. Save the sources, the few
   rules that matter and a test for each rule with your work. If a recipe can't
   express a rule, say so. Don't hide it with pose adjustments.
3. **Block out.** Start from the minimal body and build the target's own anatomy:

   ```sh
   globberator new --out base.json --template blank
   globberator describe --examples
   globberator try base.json --watch
   ```

   `try` redraws on every save and runs no checks. See `try`.
4. **Compare with the reference** from its own angle and one other. Fix the
   proportions before adding detail. See `reference-measure` and `anatomy`.
5. **Check the skeleton before animating.** Bend the joints to their limits. See
   `rig-workflow`.
6. **Animate,** then watch the clips at normal speed.
7. **Keep the versions worth checking** with `globberator keep`, and go on editing
   while the checks run. See `keep`.
8. **Review and deliver.** See `review`.

To continue an existing creature or make a variant, start from its recipe. Use an
earlier render as a design reference only when the user picks it.

## Find the right tool

| To | Topic |
| --- | --- |
| Design from a text brief, with a worked example | `designing-a-creature` |
| Bend or roll the trunk, or make its sides differ | `trunk-frames` |
| Blend a limb or part into the body, or let it slide | `rig-controls` |
| Add feet, hands, claws or a hinged piece | `tips-and-hinges` |
| Add scales, plates, spines or feathers | `rows` |
| Add a wing skin, a web, a muscle or another mass | `volumes-and-membranes` |
| Cut ridges, grooves or a scar into the surface | `sculpting` |
| Use a model made elsewhere | `import` |
| Add joints that branch | `skeleton` |
| Keep a hand or foot on something, or write a gait | `motion-ops` |
| Move single bones | `motion-controls` |
| Fold, raise or curl many bones from one value | `drivers` |
| Fill a pouch, move a face or flex a muscle | `shapes` |
| Reuse a part on several creatures in a project | `presets` |
| Finish in Blender | `blender` |

## Edit without breaking what is attached

- Find a part's UID with `globberator describe RECIPE`, and draw it alone with
  `--views part:UID`.
- Keep the UID when you revise a part. Whatever is attached to it follows.
- Test one side of a pair at rest and at its extremes before you mirror it.
- For a trait several creatures share, save a local part. Each creature may
  reshape its copy.
