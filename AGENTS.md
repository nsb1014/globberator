# Develop Globberator

This page is for changing Globberator itself. To make a creature, run `globberator`
from your project folder instead.

Globberator provides modeling, rigging, animation and visual review tools. Agents
make the creative choices.

## What we build

- **Tools, not answers.** No stock parts, preset gaits, or anything else that picks the
  design or movement. Even as an option, agents settle for it. A tool may solve an explicitly authored constraint.
- **For any creature and any agent.** Try a change on at least three different bodies.
  Don't tune it to one asset or AI model.
- **Based on how it really works.** Look up the anatomy, compare a few methods before
  choosing one, credit ideas you borrow, and check their license.
- **Complete without other programs.** Blender and others are welcome, never required.
- **Fast.** Measure `try` and `build` before and after; reuse work that hasn't changed.
  Minimize tool discovery, waits and retries, not creative refinement.
- **No bigger than needed.** Improve or remove something before adding another.

## Visual review and validity

- Review in color from useful angles and during motion.
- Review tools display actual geometry, poses, measurements and their coverage. A
  selected overlay shows the affected region and sample time; it has no overall
  creative verdict. Ordinary previews do not scan for issues.
- File integrity is enforced before export. Report unmet explicit author-declared
  targets as measured evidence, so the author can inspect and refine the export.
- Refuse only what the tool can't do, never over taste or quality.
- Do not turn generic design preferences into a gate, warning or required workflow.

## Documentation

Agents should read very little, and only when they need it.

- **Skills** offer optional command routes and explain tool behavior and its consequences.
  Their one-line descriptions are always visible. State what a setting does; never
  recommend a design or movement.
- **Commands and fields** explain themselves when looked up: what it does, what it takes,
  units, default, limits; report meanings belong in `help COMMAND results`. Keep
  that text beside the code it describes.
- **Errors** name the recipe path and the fix.
- All agent-facing text (documentation, skills, help, fields, discovery labels,
  errors, warnings and report suggestions/metadata) must be factual and agnostic
  to model, design, anatomy, motion and workflow. Describe capability, types,
  defaults, ranges, limits and observable effects, not a preference or creative
  sequence. Explicit fixes for technical validity errors remain appropriate.
- No public built-in examples. Syntax uses argument metavariables; literal input
  values belong only in internal regression fixtures.
- Keep technical facts in command help or field lookup and optional skills separate.
  No guide pages or replacement walkthroughs.

## Prove it

- Test the exported file at every detail level and on both sides. Don't trust
  the report of the code you're testing.
- Passing tests do not prove visual quality. Review the result in motion and from
  useful angles against the requested asset. The owner judges looks.
- Compare creative trials fairly: same task, model/effort, time and comparable references;
  separate first install, build/review, authoring, and final quality.
- Never skip or loosen a test to get a pass. Exports and recipes may change before 1.0;
  put what to rewrite in release notes.

## Work together

- Test what changed. Group small fixes, so the full suite runs once per batch.
- One reviewer checks and merges everything. Ask the owner about direction, looks and
  releases, not routine choices. Log confirmed bugs as you find them.
- Write for someone with a minute: the result, what you need, then details that matter.
  Say what you didn't test.
- Keep renders, evidence, finished plans, model files and private files out of the repo.

## Build and test

```sh
cd rust
cargo build --locked --release -p gb-cli
cargo test --locked --release -p gb-tools --test rows      # one test file
cargo test --locked --release --workspace                  # everything, slow
```

Code is in `rust/crates`: `gb-core` (recipe format), `gb-parts` and `gb-clay` (shape),
`gb-rig`, `gb-motion`, `gb-physics`, `gb-gltf` and `gb-game` (files), `gb-render`,
`gb-tools` (commands and review) and `gb-cli`. [Architecture](docs/architecture.md) says
why it works this way. Python tests are listed in [tests](tests/README.md).
