# Build a creature

Use the compiled `globberator` executable for the commands in these guides.
If you have only a source checkout, build once from its root with
`cargo build --locked --release --manifest-path rust/Cargo.toml -p gb-cli`
and call `rust/target/release/globberator` by its absolute path from your
project folder (or put its directory on PATH). An existing installed CLI
needs no build. Recipe edits do not need another build; rebuild when engine
source changes or after you pull the source checkout.

Run `globberator find WORDS` for the tool for a problem, and `globberator guide TOPIC`
for how to do one thing. A link to `rows.md` in a guide is the topic `rows`.

The work is the silhouette and form in plain clay, the rig, and natural motion.
When building with Globberator, author those in the recipe even if the finished brief also
asks for textures or a Blender file. Hand off the rigged clay for the optional
[Blender detail pass](blender.md); do not substitute a standalone Blender script for
the recipe. If a capability is missing, report that limitation rather than silently
switching authoring workflows. Leave fur and fine surface detail for that pass unless
it shapes the outline. Keep recipes, tries and exports in a folder of your
project made for this run, outside its versioned source.

## The loop

Edit, look, edit. Go straight to any tool you need; there is no required
order or checklist while you work.

```sh
globberator new --out base.json --template blank
globberator try base.json --views side,front
```

Edit the recipe directly, or write an ops file and pass it as a second argument
(`try base.json ops.json --views side,front`). It is optional.
`try` draws the result once, runs no checks and saves the edited recipe
for the next `try`. For direct edits in a terminal, `try base.json --watch`
redraws on each save. See [try](try.md). To see how a technique is written,
`describe --examples` lists a few small worked edits.

Choose tools according to the problem:

- **Target and form.** Use the brief and references to shape the silhouette,
  stance and actions; choose and revise reasonable assumptions when the brief
  leaves them open. See [designing a creature](designing-a-creature.md),
  [reference measurement](reference-measure.md) and [anatomy](anatomy.md).
  For a quick visual comparison, look at your `try` views beside the reference.
  For calibrated outline overlays showing missing and extra shape, use optional
  [`reference compare`](reference-compare.md); no reference checks are required.
- **Hard anatomy or motion.** If you are unsure how something works, targeted
  [research](research.md) or an isolated pose can inform the next edit. Save
  useful evidence in the project. For motion, consider what carries the
  animal's weight, what propels it and when each changes. If a recipe can't express
  the intended behavior, report the limitation rather than hiding it with pose edits.
- **Rig and skin.** Build limbs clear of the body past their roots where
  appropriate, then pose them in the usual stance. [Rig workflow](rig-workflow.md)
  and [rig pose](rig-pose.md) help diagnose difficult joins and bends.
- **Animation.** Author poses and timing using the controls you need. For a difficult
  clip, blocking a few key poses, filling in the motion and refining soft skin later
  can help. Watch
  motion at normal speed; if it looks wrong, isolate joints, skin, and
  body transfer instead of compensating blindly. See [motion controls](motion-controls.md).

When a version looks right, use `globberator keep RECIPE` to check it while
you keep working. Keep improving while changes still matter to the brief. Once
satisfied with the brief and the visible motion, run
the full checks on the exact kept version and deliver those files, not a
rebuild. Passing checks does not establish natural motion or a good design.
See [keep](keep.md) and [review](review.md). For an editable clay deliverable,
`globberator keep RECIPE --dense` keeps the full mesh; reduced game detail levels
are useful for direct game export and do not need to precede a Blender detail pass.

To continue an existing creature or make a variant, start from its recipe. Use an
earlier render as a design reference only when the user picks it.

## Find the right tool

Say what you want or what looks wrong, in your own words:

```sh
globberator find "shoulder goes flat"
```

It gives a few tools, each with a command to run, what comes back, what it changes and the page that explains it. Tools that
measure a problem come before those that repair it. `--kind measure` or `--reads glb` narrows it, and `find` alone is a short
index. It says which tools there are, not what will look good.

- `globberator help motion mend` says what one command takes. So does `--help` after any command.
- `globberator guide` lists every page and when to read it.
- `globberator guide feathers` finds the sections that mention a word.

## Edit without breaking what is attached

- Find a part's UID with `globberator describe RECIPE`, and draw it alone with
  `--views part:UID`.
- Keep the UID when you revise a part. Whatever is attached to it follows.
- Test one side of a pair at rest and at its extremes before you mirror it.
- For a trait several creatures share, save a local part. Each creature may
  reshape its copy.
