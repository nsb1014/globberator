# Develop Globberator

This page is for changing Globberator itself. To make a creature, run `globberator`
from your project folder instead.

Globberator gives AI agents tools to model, rig and animate any creature. The agent
makes the creative choices. The tool does the mechanics quickly and accurately, so
the agent can edit, look and edit again. Useful visual review is the purpose.

## What we build

- **Tools, not answers.** No stock parts, preset gaits, or anything else that picks the
  design or movement. Even as an option, agents settle for it. A tool may solve what the
  author asked for, such as bending a leg to reach a foot path.
- **For any creature and any agent.** Try a change on at least three different bodies.
  Don't tune it to one asset or AI model.
- **Based on how it really works.** Look up the anatomy, compare a few methods before
  choosing one, credit ideas you borrow, and check their license.
- **Complete without other programs.** Blender and others are welcome, never required.
- **Fast.** Measure `try` and `build` before and after; reuse work that hasn't changed.
  Minimize tool discovery, waits and retries, not creative refinement.
- **No bigger than needed.** Improve or remove something before adding another.

## Review and checks

Optional checks run only when an agent asks. Keep essential validity errors.

- Add a check only if the answer would change what an agent does, and no picture or
  existing check already shows it.
- Review in color from useful angles and during motion. Show local visual evidence
  and exact affected regions when a diagnostic finds a problem.
- A pass takes a line. A problem says what, where, how bad and what to change, worst first.
- Refuse only what the tool can't do, never over taste or quality.

## Documentation

Agents should read very little, and only when they need it.

- **Skills** say how to approach a job, what the choices cost and what good looks like.
  Their one-line descriptions are always visible, so use the words people say.
  Skills offer useful judgment, not required workflows.
- **Commands and fields** explain themselves when looked up: what it does, what it takes,
  units, default, limits. Keep that text beside the code it describes.
- **Errors** name the recipe path and the fix.
- Prefer one working example to paragraphs. Offer choices without steering toward one.
- Before adding text, look for text to remove. The guides in `rust/docs` are being
  replaced by lookups and skills; don't grow them.

## Prove it

- Test the exported file at every relevant detail level and on both sides. Don't trust
  the report of the code you're testing.
- Passing tests don't mean it looks right. Look at it in motion: the body and limbs should
  move together, and joints should look grown, not assembled. The owner judges looks.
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
`gb-tools` (commands and checks) and `gb-cli`. [Architecture](docs/architecture.md) says
why it works this way. Python tests are listed in [tests](tests/README.md).
