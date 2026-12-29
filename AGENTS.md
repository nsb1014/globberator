# Develop Globberator

This page is for changing Globberator itself. To build or animate a creature, run
`globberator guide start` using the installed or [source-built CLI](rust/README.md#run-the-cli)
directly, from your project folder.

Globberator is a general 3D generation suite for AI agents. A language model writes
code to build a creature but cannot continuously see the shape as it edits. The
core job is to let it edit, look, measure and correct quickly, for modeling,
rigging and animation on any creature.

## Find your way

| Path | Holds |
| --- | --- |
| `rust/crates/gb-core` | Recipe format, math, curves |
| `rust/crates/gb-parts`, `gb-clay`, `gb-rig` | Shapes, clay meshing, skeleton and skin |
| `rust/crates/gb-motion` | Clips: authored tracks, support schedules, ops, drivers, holds, layers |
| `rust/crates/gb-gltf`, `gb-game` | GLB files, detail levels and baked textures |
| `rust/crates/gb-physics` | Solid pieces that swing from a body, on the Rapier solver |
| `rust/crates/gb-render`, `gb-tools`, `gb-cli` | Drawing, commands and checks, the program and MCP server |
| `rust/docs` | The guides `globberator guide` prints |
| `globberator/`, `blender_tools.py` | The Blender round trip, in Python |
| `docs/architecture.md` | How it fits together, why, and what it can't do |

See also the [Rust README](rust/README.md).

## Build and test

```sh
cd rust
cargo build --locked --release -p gb-cli     # build what changed
./target/release/globberator help
cargo test --locked --release -p gb-tools --test rows      # one test file
cargo test --locked --release --workspace                  # everything, slow
```

Run the test files a change touches while you work, and everything once before you
ask for a merge. The Python tests are listed in [tests](tests/README.md).

## Rules for a change

- **Stay in scope.** Help build, rig or animate a creature. Extend existing tools
  before adding a parallel system, and stop if the gain cannot be seen or measured.
- **Build tools, not designs.** Don't add parts, showcases or code for one animal.
  Try a new tool on two creatures that need it for different reasons.
- **Research first.** Find how the real thing works and how animators or modelers
  do it. Turn each rule into a test.
- **Keep the loop short.** Measure `try` before and after changes to building,
  posing or drawing, against main and the last release. Costly features are
  opt-in; recipes that do not use them stay as fast as before.
- **Improve what exists.** Pre-release outputs, defaults and recipe fields can
  change when the result is better. Say what changed, and check that creatures
  not using the new feature look and move at least as well as before.
  If older recipes break, put what changed and how to fix them in the pull request,
  for the release notes.
- **Prove it in the exported file,** at every detail level and on both sides. Don't
  let a test trust the report of the code it tests.
- **Say what went wrong and how to fix it.** An error names the recipe path.

## Rules for a check

There are already many. Before you add one, ask what someone would do differently.

- A new finding is a warning, one per problem and not one per frame. Only output
  that is clearly broken fails.
- Name the guide page that explains it, in `for_warning` in
  `rust/crates/gb-tools/src/guide.rs`.
- Give it a name an agent can choose, in `rust/crates/gb-tools/src/checks.rs`, unless
  it is free. Its key must cover everything it reads, or an old result will stand
  when it shouldn't.
- Never skip or loosen a test to make a change pass.

## Put information where it is used

- **How to use a tool** goes in its page in `rust/docs`. List a new page in
  `guide.rs`, with a line that says when to read it.
- **What a command takes** goes in its row in `rust/crates/gb-tools/src/actions/table.rs`. Its help,
  its MCP tool and `find` come from there. Add the words people use for the problem it solves.
- **What a recipe can hold** gets a row in `FIELDS` there, so that `find` leads to its page.
- **What to do about a problem** goes in the error or warning.
- **Why it was built that way** goes in a code comment, or in `docs/architecture.md` if it
  decides more than one tool.
- **What a change proved** goes in its pull request. Don't commit evidence, renders,
  finished plans or model files.
- **This page** holds only what every change to Globberator needs.
