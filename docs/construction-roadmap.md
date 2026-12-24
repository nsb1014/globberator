# General-purpose animal construction roadmap

**Status — proposed engineering plan.** The milestones below describe future work.
Version labels group related changes for review. They are neither release dates nor
claims about available commands. The baseline is [main at fdad0cd](https://github.com/nsb1014/globberator/commit/fdad0cd).

## Outcome

Give an agent a brief, optional images and a clean project. It should be able to
choose the anatomy, place joints, construct and sculpt the body, fit reusable
parts, author movement and produce a reviewed, skinned GLB through the public
recipe, CLI or MCP interface. The same operations should work for an animal the
engine authors have never seen. The agent decides what to build. The engine
resolves the geometry, reports what it did and helps the agent correct it.

A prototype is ready for gameplay evaluation when its defining silhouette and
joint layout read from complementary views, its intended actions survive export,
and a reviewer can reproduce the build and inspect outstanding defects. A
texture pass, simulated muscles, strand grooming, facial performance, a target
engine controller and platform-specific performance certification are separate
production work. Preserve the [Blender handoff](local-handoff.md) for refinement.

**Reuse policy.** Keep the Beagle, moth and ray as showcases and regression
controls. An agent can study their techniques or continue a user-selected asset.
For a new subject it can reuse a fitting limb, rig, socket, gait or local
assembly. Species names must never silently select a complete body, gait or
set of proportions. A new benchmark may reveal a missing general operation.
Adding a constructor named after that benchmark does not close the gap.

## Where to start

The [previous implementation plan](rust-creature-implementation-plan.md) and
[acceptance audit](creature-evidence/acceptance.md) cover native parts and
coordinated motion. Keep their passing controls. Carry forward partial findings
on seam ownership, post-bake contacts, channel conflicts, calibration and
handoff. Link each new result to the affected audit row and its reproducer.
The connectivity and asset review
plans supply detailed cases for phases 4 and 6.
The [autonomous iteration follow-up](autonomous-iteration-follow-up.md)
plans blind candidate comparison and human review only at a quality plateau.
It does not change the current Phase 9 scope.

| System | Working baseline | Missing proof or capability | Phase |
| --- | --- | --- | --- |
| Spine | [Midline stations](../rust/crates/gb-core/src/recipe.rs) and [lofts](../rust/crates/gb-parts/src/body.rs) | Sideways curvature, transported frames, twist and asymmetric sections agree across all consumers | 2 |
| Skeleton | [Resolved instances](../rust/crates/gb-rig/src/graph.rs), [landmark fitting](../rust/docs/rig-fit.md) and editable pivots | Author branches, joint frames and constraints independently of generated geometry | 3 |
| Limbs | [Segment vectors, radii and girdles](../rust/crates/gb-parts/src/limb.rs) | Branching digits, explicit bend planes, arbitrary sections and reusable contact sets | 3–4 |
| Volumes | [Distance fields](../rust/crates/gb-clay/src/prim.rs) and [custom shapes](../rust/crates/gb-parts/src/prims.rs) | Multiple anchors, tissue profiles, controlled transitions and predictable weight transfer | 4 |
| Parts | 328 audited families and [presets](../rust/docs/presets.md) | Discover fit limits and compose new project-local parts without modifying the catalog | 1, 4 |
| Attachments | [Socket resolution](../rust/docs/creature-assembly.md) and shell modes | Multi-point bindings, sliding surfaces and seam lineage through remeshing | 2, 4 |
| Sculpting | Recipe shape edits, additions and cuts | Ordered, masked surface edits that survive pose and LOD changes | 5 |
| Rigging | [Automatic weights, paint, diffusion and pivot edits](../rust/docs/rig-controls.md) | Local weight repair, twist distribution and pose-dependent corrections across LODs | 3–5, 7 |
| Animation | [Direct tracks, IK, gait and fin controls](../rust/docs/motion-controls.md) | Compose actions from declared contacts and capabilities with explicit channel ownership | 7 |
| Validation | [Anatomy checks](../rust/docs/anatomy.md), [32-strip envelopes](../rust/crates/gb-tools/src/silhouette.rs), motion and GLB checks | Region masks, projected landmarks, actionable comparisons and independent review | 6–9 |

Two probes illustrate the boundary. A blank recipe with a three-station trunk,
a jointed primitive sail and lateral swimming can already export an animated
GLB. Changing the middle station's X coordinate leaves the stock trunk and
joint unchanged because the centre is fixed at X = 0. Preserve the first
case as a passing control. Turn the second into a failing regression case
before implementing phase 2.

## Sequence and ownership

Each numbered work item is a candidate pull request. Land the tests and
interface for a feature with its first implementation. Split a large change
at a point where the previous recipe path still works. The ranges are rough
single-engineer planning estimates including tests. Re-estimate after the
first geometry and constraint prototypes. The total is 24–43 engineer-weeks
if performed sequentially, excluding the phase 5 research checkpoint.

| Milestone | Deliverable | Depends on | Weeks |
| --- | --- | --- | --- |
| [1 · v0.2](#phase-1) | Motion-free blank default, legacy controls and warn-only diagnostics | Current main | 2–3 |
| [2 · v0.3](#phase-2) | 3D spines and cross-sections | 1 | 2–4 |
| [3 · v0.4](#phase-3) | Skeleton, constraints and limb branches | 1, frame contract from 2 | 3–5 |
| [4 · v0.5](#phase-4) | Volumes, reusable parts and attachments | 2–3 | 3–5 |
| [5 · v0.6](#phase-5) | Local sculpting and weight preservation. Fine detail is a research checkpoint | 4 | 4–7 |
| [6 · v0.7](#phase-6) | Visual comparison and review | 1 for masks, 3–5 for attribution | 2–4 |
| [7 · v0.8](#phase-7) | Motion composition and deformation repair | 3–4, review metrics from 6 | 4–7 |
| [8 · v0.9](#phase-8) | Independent construction trials | Frozen rules in 1, full run after 7 | 2–4 |
| [9 · v1.0](#phase-9) | Compatibility, performance and distribution | 8 | 2–4 |

The first useful checkpoint is the [swimmer integration slice](#integration-slice)
after phase 4. Repeat that build after phase 5 with a local contour edit.
Review and motion work can begin earlier using the existing mesh and rig.

**Required for the core prototype.** Phases 1–4, phase 5 items 1–3 and 5,
and phases 6–9. Phase 5 item 4 (fine detail that survives retessellation)
is a research checkpoint. Its fallback is a normal-map bake plus the
[Blender handoff](local-handoff.md). A failed checkpoint does not block
later phases, and the release claim excludes it.

<a id="integration-slice"></a>
### Swimmer integration slice (phases 2–4)

One recipe carries through three phases. Each phase extends the previous
phase's fixture instead of starting a new one. This slice is the exit test
that gates the next phase. Broader profile, seam and IK work keeps its own
tests inside the phase and does not gate the slice.

| After | Edit to the same swimmer | Must hold on the exported game GLB |
| --- | --- | --- |
| Phase 2 | Move station `mid` 0.35 recipe units along +X in a version 2 recipe | The station-bound `bend` joint's world bind position moves exactly +0.35 in X. The sail's mount point and its descendant joints sit where the translated and rotated transported frame puts them, not at a universal +0.35 world X. The top-view decoded mask changes. The `swim` clip still exports |
| Phase 3 | Branch a two-tip fin chain from `bend`, then repeat the station move | Both tips follow the station delta. Paired fins stay opposite in the local lateral axis, not world X |
| Phase 4 | Span a thin membrane between the two fin tips | The membrane roots stay seated at rest, fold and extension on every exported game LOD, with the `swim` clip playing |

**Units and space.** Express distances in recipe units, as stored in the
recipe. Assert world-space bind positions, computed from the exported
GLB's inverse bind matrices, and the resolver's world rest positions.
Assert both, because the existing `rig resolve` `rest` field is
root-relative. Assert local-frame deltas through the shared frame
evaluator. Use 1e-5 recipe units for resolver values and 1e-4 for
decoded GLB matrices.

The numeric delta applies to a joint bound to the moved station, in bind
space. An off-axis mount or a descendant tip is asserted at the position
its own translated and rotated local frame gives, computed independently
of the engine's evaluator. Assembly grounds the creature on its lowest
clay point, so a station move can shift every bone by one common vertical
offset. Measure deltas relative to that shift and report it.

**What survives an edit.** Station IDs, bone export names, part and limb
UIDs, socket IDs and clip names stay unchanged. Bones unaffected by an
edit keep their world rest transforms within the tolerance. Bones
affected by a station move change by exactly the authored delta. The
resolver reports any other change as a diagnostic.

**Consumers covered.** Body lofts, mounts, surface queries, paired mounts,
skeleton placement, motion rigs (`gb-motion` `quadruped.rs`, `pose.rs`,
`anim/rig.rs`), playback (`gb-tools/src/playback.rs`), behaviour
(`gb-tools/src/behavior.rs`), mirroring (`gb-rig/src/layout.rs` side
sign, paint mirroring, `rig inspect` pairs) and debug overlays.

### Shared engineering contracts

- **One source of truth.** Keep authored IDs and parameters in the recipe.
  Resolve station frames, instances, joint parents, sockets, shape owners
  and contacts once per revision. Mesh generation, motion, inspection and
  export consume the same results. Keep transform parents, skin influences
  and motion dependencies separate. Avoid a second skeleton in the viewer.
- **Code boundaries.** Put data types, units and validation in `gb-core`,
  geometry in `gb-clay` and `gb-parts`, hierarchy and weights in `gb-rig`,
  motion in `gb-motion`, and evaluation in `gb-tools`. Extend `gb-game`,
  `gb-gltf` and `gb-render` where the output contract changes. Start with
  modules. Extract crates only when dependencies and test boundaries justify it.
- **Compatibility.** Preserve the current reader and existing authored recipes.
  Recipes declare `"version": 1` today. `"version": 2` is the opt-in
  boundary, introduced in phase 2. Only a version 2 recipe rejects unknown
  fields and honours new construction fields such as station `x` and `roll`.
  A version 1 recipe keeps its current geometry and playback even when it
  contains those fields: they are reported as ignored and never applied.
  Moving to version 2 is an explicit migration written to a new destination
  that states which ignored fields it now applies. Convert old input in
  memory and retain the old evaluation path for unchanged controls. Reject
  unsupported versions at `/version` with a repair example. Keep a copy of
  the source and allow replay with the previous binary.
- **Edits.** Extend [revision-checked operations](../rust/docs/topology-edits.md).
  Resolve and validate a candidate before writing it. A failed batch leaves
  the original untouched. Give every derived result an engine build, library
  lock, recipe revision and relevant reference digest. Invalidate stale
  results and explain which dependency changed.
- **Interfaces.** Implement a shared command handler, then CLI help, MCP
  schema, usage examples and matching error tests. The proposed operation
  names below are design vocabulary. Publish only operations the installed
  engine can execute. Report defaults, clamps, ignored inputs and unsupported
  features. Keep binary assets out of JSON responses unless explicitly requested.
- **Evidence.** Each PR includes one successful case, one intentional fault,
  a legacy control and the exact commands to reproduce them. Keep small
  hand-authored test inputs in the repository. Keep renders, exports,
  user references and large reports in the build directory. Record differences
  in a short acceptance table alongside the tests.

<a id="agent-review"></a>
### Agent review across phases 7–9

Start with the existing [inspection](../rust/docs/inspect.md),
[rig views](../rust/docs/rig-inspect.md), and [phase 6](#phase-6)
reference and candidate reports. Extend them before adding commands.
For each exercise, keep a baseline, locate the fault, change one control,
compare at the same pose and camera, then undo the edit and verify recovery.
Return compact structured findings with links to static images by default.
Keep generated evidence in the run directory outside the repository.
The agent must be able to complete the review without a browser.

[Phase 7](#phase-7) exercises motion diagnosis, [phase 8](#phase-8)
tests the workflow on development examples, and [phase 9](#phase-9)
checks it in the packages. Each phase still needs separate clearance.
Reserve hard failures for objective contracts such as a broken binding
or an exceeded contact tolerance. Record style and likeness observations
for human review.

<a id="phase-1"></a>
## Phase 1 · Motion-free blank default and legacy controls

**Goal.** A newly generated project carries no animal-specific anatomy or
motion. Existing recipes and explicit `--template quadruped` behave exactly
as before. Start in [the dispatcher](../rust/crates/gb-tools/src/cmd.rs),
[recipe operations](../rust/crates/gb-tools/src/ops.rs),
[templates](../rust/crates/gb-tools/templates) and
[MCP definitions](../rust/crates/gb-cli/src/mcp.rs).

Phase 1 is a runnable checkpoint. It adds no CI, packaging, strict schema
or catalog-wide metadata. Each check below runs from a repository
checkout with Cargo.

1. **Capture current behaviour.** Pin small JSON fixtures under
   `rust/crates/gb-tools/tests/fixtures/`:
   - the explicit quadruped's generated recipe, resolved bone names and
     parents, fitted contacts and built clip names
   - a standalone native core with no spine, as the core control
   - a six-leg recipe's selected clips, animation deck and dispatch
     reasons, as the baseline phase 7 must improve on
   - a recipe made from the old blank, which builds `idle`, `walk`, `run`
     and `roar` today

   The three showcases stay covered by `showcases_pass_hard_gates`. Only a
   few callers rely on the implicit default: the default at `cmd.rs:436`,
   the help text, the MCP `template` description and `rust/docs/rig-fit.md`.
   Every repository script and test already passes `--template`.
2. **Make the default blank and motion-free.** `new` without `--template`
   writes `blank`. The blank template, whether chosen by default or
   explicitly, adds `"motion": {"include": []}`. The existing dispatcher
   already treats an explicit empty `include` as no clips, so the built GLB
   has no animations. Recipes without `motion.include` keep their current
   playback, including recipes made from the old blank. Explicit
   `--template quadruped` output stays byte-identical. When the flag is
   omitted, the `new` response adds `"defaulted": true` and a `note` naming
   `--template quadruped`. Update help, the MCP schema and the documentation
   together, and make every documented `new` command pass `--template`.
   Document the blank's two stations and its `pelvis` and `chest` labels as
   editable identifiers. Adding motion is an explicit edit, such as an
   authored `motion.locomotion` and `include`.
3. **Replace the trunk with a core.** Use the existing `swapCore`
   operation through `rig resolve --ops OPS.json --revision SHA`
   ([topology edits](../rust/docs/topology-edits.md)). Swapping the blank's
   `spine_body` for a native core removes `spine`, `rig.spine` and the
   `pelvis` and `chest` bones, leaving no phantom bones. Test it from the
   default blank and keep the standalone native core as a separate control.
4. **Report ignored input without changing it.** When a recipe loads for
   `build`, `check`, `render`, `rig resolve`, `apply` and `describe RECIPE`,
   return `warnings` entries with a JSON Pointer `path`, a `code`, a message
   and a repair hint. Cover unknown top-level keys and station keys other
   than `id`, `y`, `z`, `w` and `h`, such as `/spine/1/x`, as
   `recipe.ignoredField`. Warnings never change geometry, playback, output
   files or the exit status. Reject a `version` newer than the engine
   supports at `/version`. Strict rejection and station `x` and `roll` wait
   for the version 2 boundary in phase 2.
5. **Show the smallest runnable examples.** Add three examples to `describe`:
   a limb chain, a jointed primitive chain and a spine mount. Each applies
   to a fresh blank independently, and the tests build each one.
   Exhaustive per-family fields, bounds, hosts and fit evidence move to
   [phase 4](#phase-4) item 5.
6. **Freeze the benchmark rules.** Commit the [phase 8 protocol](#phase-8),
   brief manifests, source permissions, measurement definitions and
   acceptance criteria before tuning geometry. Record baselines only under
   the frozen rules. Keep the final holdout briefs out of the repository.

**Exit tests.** A new test target, `cargo test --manifest-path rust/Cargo.toml
--locked --release -p gb-tools --test blank_default`, drives the shared
command handler that the CLI and MCP both use:

- **Default parity.** `new --out A` and `new --template blank --out B`
  write identical recipes. The MCP `new` tool with and without `template`
  produces the same file. The recipe has no limbs or parts and has
  `motion.include` set to `[]`. `cargo test -p gb-cli` covers the MCP
  argument mapping.
- **Exported proof.** Parse the exported GLB from the default blank. It has
  zero animations and one skin. The blank plus an authored axial swim
  exports exactly one `swim` animation.
- **Legacy control.** `--template quadruped` matches its pinned recipe,
  bones, contacts and clip names. The old-blank fixture still builds
  `idle`, `walk`, `run` and `roar`. The native core and six-leg fixtures
  match their captures.
- **Core swap.** `swapCore` from the default blank to a native core
  previews and writes a recipe with no `pelvis` or `chest` bone.
- **Atomic failure.** Hash the source before and after each of these, and
  confirm no output file is written:
  - a stale edit: `rig resolve --ops OPS.json --revision WRONG --out
    NEXT.json` returns `rig.stale`
  - an invalid field: `apply` setting a negative station `w` returns the
    field path
  - a missing host: `attach --on MISSING` names the missing UID
- **Ignored field.** A version 1 recipe with station `x: 0.35` reports
  `/spine/1/x`. Its resolved graph and decoded top-view mask equal the
  control's.
- **Regression.** The four baseline commands in
  [verification](#verification-and-handoff-between-phases) pass. A new
  agent can follow the [blank swimmer exercise](../rust/docs/designing-a-creature.md)
  from the repository documentation.

**Deferred from phase 1:**

| Item | Moves to |
| --- | --- |
| CI workflow and packaged docs | Phase 9, or a separately scoped tooling PR |
| Strict validation, station `x` and `roll`, migration | Phase 2 (version 2) |
| Exhaustive catalog capability metadata | Phase 4 item 5 |
| Six-leg gait without the old path | Phase 7 |

<a id="phase-2"></a>
## Phase 2 · Three-dimensional spines and section profiles

**Goal.** A local station edit moves the trunk, its mounts, the corresponding
bones and the measured silhouette by the same authored amount.

1. **Station data.** Add optional lateral position `x` and `roll` under
   `"version": 2`, preserving the existing Y-up, +Z-forward convention, units
   and half-width/half-height semantics. Use degrees at the recipe
   boundary, as `theta` does. Reject duplicate IDs, non-finite coordinates,
   coincident neighbours, zero or negative radii and unknown fields in a
   version 2 recipe. A version 1 recipe keeps ignoring `x` and `roll`, with
   the phase 1 warning. Add `migrate RECIPE --to 2 --out NEW.json`, which
   writes a new file and lists each previously ignored field it now applies.
2. **Curve and frame evaluation.** Interpolate XYZ against cumulative distance.
   Derive tangents and parallel-transport a lateral axis from a declared or
   deterministic initial frame. Apply interpolated roll around the tangent.
   Handle vertical segments and inflections. Report a reversal that lacks a
   unique frame with the offending station pair and a suggested intermediate
   point. Never infer left and right from world X on a bent trunk.
3. **Section evaluator.** Implement ellipse first, then superellipse, independent
   left/right and dorsal/ventral extents and a closed custom contour. Define
   winding, seam origin, interpolation and resampling between dissimilar
   contours. Detect self-crossing rings and foldovers between stations.
   Require simple closed contours for the first implementation.
4. **Migrate consumers.** Route body lofts, angle/depth mounts, surface queries,
   paired offsets, skeleton placement, fit, scale and debug overlays through
   the same frame evaluator. Motion rigs, playback, behaviour checks and
   mirroring also read the trunk, and they must use it too (see the
   [integration slice](#integration-slice)). Replace the hard-coded lateral
   axis in `Spine::frame_at` and `gb-parts/src/body.rs`. Apply the pair side
   sign to the transported lateral axis, not world X. Attach a `grep`
   inventory of remaining world-X assumptions to the PR. Distinguish axial
   length from projected forward span in measurements. Preserve the existing
   traced profile path and explain which controls it owns.
5. **Inspection.** Draw centreline, station IDs, local axes, section boundaries
   and mount normals in the rig report. Expose station samples by ID and
   arc fraction so an agent can diagnose a flipped mount without guessing.

**Exit tests.** The phase 2 row of the [integration slice](#integration-slice)
gates phase 3. Inside the phase, build a straight control, vertical section,
sideways S-bend, rolled asymmetric body and tight turn. Check continuity
through the inflection. A folded profile fails with a station ID. Legacy
version 1 fixtures, including one that carries an ignored `x`, retain their
measured spans and bind transforms. Migrating twice produces the same file.

**Deferred from phase 2:**

| Item | Moves to | Acceptance evidence |
| --- | --- | --- |
| Closed custom section contours (item 3): winding, seam origin, resampling between dissimilar contours and self-crossing rings | Phase 4 item 2, with sampled width/depth profiles | A version 2 station with a closed contour lofts through a neighbour with a different point count without twisting its seam. A self-crossing contour fails at its station pointer and writes nothing. Ellipse and superellipse stations keep their phase 2 output |
| Strict validation of fields nested in limbs, parts, mounts and params | Phase 3 item 1, with the joint-tree schema | An unknown key inside a limb, mount or part in a version 2 recipe fails with `recipe.unknownField` at its full pointer and writes nothing. Version 1 keeps warning only. Every template, showcase and `describe --examples` recipe migrates and validates |
| Library tips, `on`/`onLimb` children, tip hinge invariants and motion capability frames that mirror world X | Phase 3 item 5, per-branch local frames | A library tip, a child on a paired part and its capability frame on a bent version 2 trunk sit at the local mirror, and both sides pass `rig.reflection` |
| Motion strokes, outward and clearance directions that use world X per side | Phase 7, finished in the Phase 7 follow-up (outward on the mount frame in Phase 7; ground travel and footprints planned in the trunk's heading in the follow-up) | A paired fin or leg on a bent trunk strokes and clears symmetrically about the local midplane in a reimported clip |

<a id="phase-3"></a>
## Phase 3 · Skeleton authoring, branching limbs and constraints

**Goal.** Let the agent pose a skeleton before it decides what skin will
cover it. Extend [rig layout](../rust/crates/gb-rig/src/layout.rs),
[rig edits](../rust/crates/gb-tools/src/rig_edit.rs) and
[landmark fitting](../rust/docs/rig-fit.md).

1. **Author a joint tree.** Define stable IDs, optional parent, local rest
   translation and orientation, pivot, optional station binding and export
   name. Resolve parent order independently of declaration order. Allow
   multiple top-level branches under one explicit scene root. Reject cycles,
   duplicate names after mirroring, invalid axes and missing parents.
2. **Unify old and new chains.** Compile generated spines, limbs and primitive
   chains into the same resolved joint representation. Allow an authored
   chain to bind an existing shape and a shape to reference an existing
   chain. Define one owner per rest transform. Reject contradictory explicit
   and generated definitions. Preserve socket and clip references by ID.
3. **Edit topology.** Support insert, branch, split, reparent, mirror,
   detach and remove. Reparenting preserves world rest transforms by
   default. Preview descendant changes and affected tracks, attachments,
   constraints and weights. Require an explicit remap when removal would
   orphan a live reference. Keep construction edits distinct from pivot-only
   corrections on a finished sculpt.
4. **Define joints and reach.** Implement fixed, hinge and swing/twist
   constraints in local frames. Specify reference pose, signed limits,
   bend plane, pole target and end effector. Start with two-link IK,
   then bounded iteration for longer chains. Return residual distance,
   active limits and convergence state for unreachable targets. Detect
   dependency loops before solving. Preserve existing limb bend limits.
5. **Generalise appendages.** Give each branch independent segment offsets,
   section profiles, local frame, optional girdle, terminal sockets and
   zero or more contact patches. Permit unpaired, mirrored and repeated
   chains. Use the same interface for a digit, antenna or tentacle.
   Keep locomotion roles explicit and optional for static structures.
6. **Round trip.** Render a skeleton-only draft with axes and limit arcs.
   Bake supported motion to ordinary GLB transforms. Verify bind matrices,
   parent indices and attachment transforms after reimport. Retain authoring
   constraints in the editable project and report what an exported runtime
   can reproduce.

**Exit tests.** The phase 3 row of the [integration slice](#integration-slice)
gates phase 4, with IDs and rest transforms preserved as it specifies.
Inside the phase, reparent one branch and verify rest preservation. Mirror
a limb with an asymmetric bend limit, exercise both extreme poses, and
verify an unreachable target produces a finite bounded solution. A cyclic
edit and orphaned clip fail atomically. A normal quadruped and a spineless
core retain their old rigs.

Phase 3 resolved the phase 2 deferrals of strict nested fields and local
frames for library tips, children and capability frames
([evidence](construction-evidence/phase-3.md)).

**Deferred from phase 3:**

| Item | Moves to | Acceptance evidence |
| --- | --- | --- |
| Swept section profiles along an authored branch, and an authored girdle (item 5) | Phase 4 item 2, with sampled width/depth profiles | A mirrored authored branch with a sampled profile and a girdle builds both sides as local mirrors, and its clay follows a station move with the joints |
| Sockets on authored joints that `attach`, `swapTip` and search can target (item 5) | Phase 4 item 1, anchor contract | A library tip seated on an authored joint's socket follows a reparent with world rest preserved, and its preview names the socket |
| Contact patches with area on authored branches (item 5) | Phase 7 item 1, with support groups; done in the Phase 7 follow-up for branches of two or more joints with a heel and a toe | A patch on an authored foot plants in a reimported gait clip with bounded drift |
| Strict validation inside `body.params`, `motion`, `skin`, `anatomy`, `expectations` and `rig`, and inside a catalog control's own value | Phase 9 item 1, compatibility matrix | An unknown key in each block fails at its full pointer in version 2 and writes nothing; version 1 loads it with a warning at that pointer; every template, showcase and example still validates |

<a id="phase-4"></a>
## Phase 4 · Volumes, individual parts and surface connections

**Goal.** Construct distinct silhouettes around the same joint hierarchy
and maintain plausible connections when that hierarchy moves.

1. **Anchor contract.** Define anchors in station, joint, socket and surface
   coordinates with local offsets and explicit side selection. Resolve bone
   anchors before meshing and surface anchors against a named preceding
   surface. Reject circular evaluation. Report missing or displaced anchors
   after a host edit. Keep structural supports distinct from skin influences.
2. **Broad masses.** Implement swept and fusiform volumes with two or more
   anchors, sampled width/depth profiles, asymmetric bulges and taper.
   Add connective lofts, ridges, grooves and soft outer envelopes through
   the existing distance-field operations. Model bone prominence, muscle
   belly, fat coverage and soft tissue as independently editable shapes.
   Define blend radius, operation order, material/region tags and influence
   falloff. Warn when a requested feature is smaller than the mesh resolution.
3. **Membranes and shells.** Bridge ordered anchor rails with a controlled
   patch grid. Define thickness, edge support, interpolation and normalized
   weights across both rails. Preserve a separate mesh for a thin moving
   membrane when voxel fusion would erase it. Detect crossed rails,
   inverted faces, unintended gaps and collapsed spans at folded poses.
4. **Attachments.** Extend existing joined, continuous and independent modes.
   Distinguish fixed sockets, multi-anchor seams and bounded sliding
   attachments. Specify whether each connection must weld, overlap or
   remain clear. Preserve attachment IDs and source-region attribution
   through field union, simplification and export. Recheck seating on the
   actual exported mesh. A single connected component cannot prove that
   a particular seam is correctly joined.
5. **Reusable local components.** Extend [presets](../rust/docs/presets.md)
   with named inputs, units, mounts, supported ranges, part dependencies
   and remappable joint IDs. Add comparison renders and search by shape,
   function, socket and tested range. Support composing local components
   as recipe data without executing project code or modifying the locked
   library. Warn about a fit outside sampled controls. Keep the agent free
   to author a fresh component.
6. **Weight transfer.** Carry the owning shape and supporting bones to the
   initial weight solve. Constrain diffusion to connected regions, preserve
   explicit paint, normalize after pruning and report lost influence.
   Check seams after posing and after each LOD reduction. Report shared
   skin extending beyond a declared root region.

**Exit tests.** The phase 4 row of the [integration slice](#integration-slice)
is the first core-prototype checkpoint. Inside the phase, create lean and
heavy trunks with identical joint transforms. Swap a tip on one pair and
confirm neighbouring limbs are unchanged. Intentionally cross the membrane
rails, detach a tip and fuse a free limb to its neighbour. Identify the
correct failing attachment in each case. Repeat the
catalog audit for affected families and
run all 328 before expanding the supported matrix.

Phase 4 resolved the phase 3 deferrals of branch profiles, girdles and
sockets on authored joints ([evidence](construction-evidence/phase-4.md)).
Ridges, grooves, bone prominence and muscle bellies are written as thin or
bulging volumes, subtracted for a groove
([volumes](../rust/docs/volumes-and-membranes.md#volumes)).

**Deferred from phase 4:**

| Item | Moves to | Acceptance evidence |
| --- | --- | --- |
| Bounded sliding attachments (item 4) | Not supported after Phase 7. A slide needs an auxiliary bone and a rest-pose limit in the export, which the Phase 7 deformation work did not build. Phase 9 verifies the limitation and does not hide it in compatibility work; the Phase 8 cat's sliding shoulder is reported blocked until it passes | A part bound to a slide range on its host moves along it in a reimported clip, stops at both bounds and stays seated on every game LOD. Both endpoints must be reached and the seating checked on every LOD |
| A soft outer envelope over a group of shapes, as its own operation (item 2) | Phase 5 item 3, broad edits | An envelope offset round a named group builds one continuous surface, keeps every joint transform and lists its region on every LOD |

<a id="phase-5"></a>
## Phase 5 · Reproducible local sculpting

**Goal.** Let an agent refine cheeks, recesses, crests and folds through
small reviewable edits. Preserve the authored skeleton and unedited regions.

1. **Operation stack.** Store an ordered list of operations with ID, stage,
   target owner, frame, mask, falloff, radius, strength, mirror policy and
   optional deterministic seed. Resolve in rest space. Support preview,
   reorder, disable and undo by replay from source. Identify the operation
   responsible for a failed build.
2. **Masks first.** Support sphere, capsule, plane, curve, named region and
   dominant-weight filters plus union, intersection, inversion and protected
   seams. Specify when weights are sampled. A pre-mesh operation cannot
   depend on weights computed later. Mirroring uses the authored pair frame.
   Show selected area and a before/after displacement heatmap.
3. **Broad edits.** Add inflate, deflate, smooth, grab, flatten, bend,
   twist and taper to the field or construction layer. Bound the affected
   region, update field sampling bounds and re-evaluate affected attachments.
   Keep a slow full rebuild as the reference for any incremental update.
4. **Fine detail (research checkpoint).** Time-box a spike before committing
   to this item. Its kill criterion: if edits cannot keep their anatomical
   region through a tessellation change on the swimmer, ship a normal-map
   bake plus the Blender handoff instead, and exclude the feature from the
   release claim. Add pinch, crease, scrape, projection and localized
   displacement after meshing where necessary. Use stable region and
   surface coordinates so edits survive retessellation. Recompute normals,
   tangent space, UV-dependent bakes and weights where needed. Report
   ambiguous remaps and any feature lost on a lower LOD. Define when
   high-frequency detail should bake to a normal map.
5. **Repair workflow.** Run checks for foldovers, collapsed faces, holes,
   accidental bridging, contact changes and weights escaping masks.
   Return the affected bounds, IDs and suggested smaller edit. Keep the
   last good candidate until a replacement passes review.

**Exit tests.** Items 1–3 and 5 gate phase 6. Item 4 reports its checkpoint
result separately. Raise a small ridge on one side of the swimmer, carve a
groove beside it and smooth the transition while protecting the membrane.
Repeat on a mirrored face with two recessed orbits and a unilateral scar.
Verify no displacement beyond the mask and its declared transition band
against the dense reference surface. Disable all edits and recover the
baseline. Change tessellation and check the features remain on the same
anatomical regions. Deliberate seam damage produces an actionable finding.

**Midpoint trial.** Give a fresh agent a fictional horned feline brief.
Require original geometry through public tools for this trial. Record
where a workaround or manual sculpt is still needed. Inspect the head,
paws, ears, horn roots and tail in untextured views. Keep the subject,
reference images and outputs outside the framework and release archives.
Use the findings to prioritize missing operations.

<a id="phase-6"></a>
## Phase 6 · Reference comparison and visual review

**Goal.** Explain where the candidate differs from its brief and which
controls are likely to help. Build on [reference measurement](../rust/docs/reference-measure.md),
[anatomy validation](../rust/docs/anatomy.md), [inspection](../rust/docs/inspect.md)
and [optimization](../rust/docs/optimize.md).

1. **Reference manifest.** Record the role of each source, camera and pose,
   orientation, crop, scale anchor, visible and occluded landmarks, mask,
   confidence and provenance. Separate user-approved design from generated
   views and anatomical proxies. Identify contradictions between views.
   For text-only projects store the intended proportions and assumptions.
   Missing images must leave image comparisons unevaluated.
2. **Projection.** Reuse the renderer's camera convention. Keep the legacy
   32-strip profile for compatibility. Add aligned full masks, signed
   missing/excess overlays, contour distances and reprojection of named
   landmarks. Support per-region masks and an explicit ignore area. Lock
   scale and alignment across candidate comparisons. Record the transform
   applied, and reject views with incompatible pose or unknown calibration
   for quantitative scoring.
3. **Metrics.** Report intersection over union for silhouettes, median and
   95th percentile symmetric contour distance divided by the calibration
   span, and per-landmark pixel and normalized error. Report the count of
   usable landmarks and mask coverage. Handle empty regions as unavailable.
   Use a held-out view to detect improvements that only fit one angle.
4. **Diagnosis and repair.** Associate discrepancies with visible shape IDs,
   joints and operation IDs. Suggest a small set of editable controls.
   Reuse constrained search for continuous variables. Bound changes by
   the approved brief and keep original reference measurements fixed.
   Show gains, regressions and unchanged regions for every proposal.
5. **Review output.** Extend the existing run report with aligned renders,
   a candidate comparison, skeleton and weight overlays, clip/contact
   plots, and a machine-readable list of findings. Include severity,
   evidence path, frame time, LOD, owner and a command to reproduce.
   Link the offline viewer when available. Keep the static sheets and
   JSON usable without a browser. Show separately which checks passed,
   failed, were skipped or need artistic review.

**Exit tests.** Start from known orthographic projections. Shift an eye,
shorten a limb, remove an internal gap and broaden the trunk separately.
Identify the affected region and direction even when the legacy outer
profile is unchanged. Ignore a marked occlusion. A wrong camera must
produce a calibration finding. Compare two iterations against the same
sources and demonstrate detection of a regression in the held-out view.
A clean GLB with the wrong silhouette must still fail the relevant
declared design check.

<a id="phase-7"></a>
## Phase 7 · Composable motion and deformation repair

**Goal.** Use the rig's actual supports, effectors and limits to determine
available actions. Keep specialized solvers for cases they already handle well.

1. **Capability discovery.** Extend [dispatch](../rust/crates/gb-motion/src/dispatch.rs)
   with explicit chain membership, contact patches, support groups, optional
   effectors, symmetry, joint limits and motion axes. Derive the legacy
   mapping from existing roles. Have `motion plan`, animation discovery
   and baking consume the same decision. Explain the selected solver,
   unmet prerequisites, defaults, overrides, clamps and unused tracks.
2. **Composable tracks.** Define typed inputs for oscillation, travelling
   wave, reach, track, grip, follow, compress and extend. Define plant,
   release, swing and balance as coordinated operations with contact events.
   Specify units, spaces, phase, easing, blend weight, loop boundary and
   priority. Validate dependency order. Reject ambiguous writes to a joint
   unless an explicit blend or override resolves them.
3. **Gaits.** Start with one support chain and a two-chain alternating
   pattern. Extend to a configurable sequence of support groups, duty
   factors, stride lengths and foot roll. Plan body transfer and girdle
   travel before IK. Evaluate planted contacts in travel space and apply
   root displacement exactly once. Handle deliberate aerial intervals
   separately from slow weight-bearing support. Keep the current quadruped
   fallback available to old recipes and report when it runs.
4. **Deformation.** Add twist distribution and optional auxiliary bones.
   Use pose tests to locate volume loss, shared weights and stretching.
   Offer bounded local paint or diffusion corrections first. For residual
   failures implement pose-driven corrective shapes with explicit drivers,
   transfer to each LOD and baked weight tracks for compatible GLB playback.
   Report unsupported export or handoff paths before accepting the correction.
5. **Secondary motion.** Apply bounded follow-through after primary posing.
   Lock planted effectors and protected seams. Re-evaluate contacts, limits,
   clearance and intersections after corrections. Preserve the existing
   deterministic ordering and pass budget for legacy motion. Report
   residuals when the solver runs out of iterations.
6. **Exported playback.** Sample actual vertices and contacts from the
   serialized GLB at key times, midpoints, plant/release boundaries and
   loop wrap. Compare with the engine sampler and independent Three.js
   playback. Inspect both in-place and root-motion versions. Keep slow
   support, dynamic recovery, intentional shell overlap and self-collision
   as distinct findings.
7. **Diagnose one seeded fault.** Follow the [agent review](#agent-review)
   workflow. Report clip, affected interval, worst sample time, LOD,
   chain and mesh region. Provide matched crops of the worst baked pose
   and the preceding and following samples. Compare the rest surface,
   bone paths and weight overlay to explain whether geometry, motion or
   weights are the likely cause. Name the editable control and show the
   measured effect of one reversible edit on the same clip and samples.

**Exit tests.** Animate the curved swimmer with an axial wave and folded fin
tips. Produce a staggered six-leg gait without calling a four-leg fallback, and
compare it with the six-leg capture from phase 1.
On one rig, author two visibly different strides and verify measured timing.
Seed a slipping support, double root displacement, reversed joint axis,
conflicting tracks and a between-key crossing. Each must identify the
affected chain and time interval. A rigid control must remain clean.
Recheck deformation after an intentional weight repair across all LODs.
Include the diagnosis and before/after crops in the handoff. For the
six-leg control, align front and side views with planted intervals and
chest and pelvis trajectories on one timeline. Use these to inspect body
transfer. Leave the amount and character of sway to the author.

<a id="phase-7-follow-up"></a>
### Phase 7 follow-up and support limits

The [Phase 7 decision](https://github.com/nsb1014/globberator/pull/58#issuecomment-7903365513)
accepts [the revised controls at ad7cc9e](https://github.com/nsb1014/globberator/pull/65#issuecomment-7903346426).
Keep these as ordinary regression tests alongside the legacy capture.

- Rotate the same assembled asset 45° and compare every baked translation
  and rotation key against the rotated straight clip within 0.0001.
  Separately rebuild at 45° and 90° with swing clearance active. After GLB
  reimport, compare each side to the straight control in the mount frame
  at 32 matching phases. Allow at most 0.02 m difference per pair.
- Measure left and right clearance half a cycle apart on the straight and
  turned builds. Keep each pair below 0.02 m. **The original 0.01 m target
  remains unmet.** The straight control already shows about 0.015 m on
  the middle pair with sequential clearance. Defer that target to a
  clearance solver change. Report measured asymmetry by pair whenever
  a benchmark requires mirror symmetry and flag unmet requirements.
- Put an authored foot in the same support schedule as generated legs.
  Verify a nonzero patch area and measure heel, toe, inner and outer
  marker drift through serialized stance. Check slip, ground contact
  and flatness. The solver plants heel, sole and toe. The side markers
  measure motion only. Pressure and friction remain unsupported.

Keep authored root hinge limits and authored support checks on game LODs
out of support claims until verified. Report the heading fallback for
world-frame mounts and uneven bone scales.

**Bounded sliding was unsupported here. Straight slides have since been [built](../rust/docs/rig-controls.md#slide-a-part-along-a-line).** Track implementation and
the required auxiliary bone and export work separately from phase 9.
Retain the following test for future support claims. Bind a part to a slide
range on its host, reimport the baked clip and show it reaches both limits,
stays within them and remains seated throughout playback on every game LOD.
Phase 9 verifies the documented limitation. Keep the frozen briefs intact
and mark any unmet requirement, including the cat's sliding shoulder,
blocked in the [phase 8](#phase-8) results.

Report typed plant and release as assertions on baked contacts. Exclude
protected seam locking, corrective shape export and unverified one-chain
or aerial playback from support claims until demonstrated.

**Phase 7 follow-up (after review).** Two carryovers finished without a new
phase: locomotion on a version 2 trunk turned away from +Z is planned in the
trunk's heading, and an authored branch of two or more joints with a heel and a
toe is a support in the same schedule as the generated legs
([evidence](construction-evidence/phase-7.md)). Typed plants remain checks of
the baked pose, not a solver. Bounded sliding attachments and their auxiliary
bones are unsupported; protected seam locks, corrective-shape export and
untested gait shapes stay out of the support claims. If a frozen brief needs
an unsupported feature, the benchmark reports the requirement as blocked.

The heading is bounded apart from the baseline. The baked clip on a turned
asset equals the straight clip turned, to 5.96e-8 over every key, and the
GLB-level per-phase footprint difference from the straight trunk is under 2 cm
at 45° and 90°. The absolute 1 cm per-pair clearance symmetry that Phase 2
asked for is not met by the straight control (its middle pair is 1.5 cm,
the solver's sequential clearance, unrelated to heading). It is deferred to a
clearance-solver change outside this follow-up, bounded at 2 cm by the retained
test, and a benchmark that needs mirror-symmetric clearance reports the pair
asymmetry it measures. An authored support's patch may have width: every
declared contact point is exported as a marker and audited, but the solver
plants heel, sole and toe only, and no pressure or friction is modelled.

Include the diagnosis and before/after crops in the handoff. For the
six-leg control, align front and side views with planted intervals and
chest and pelvis trajectories on one timeline. Use these to inspect body
transfer. Leave the amount and character of sway to the author.

<a id="phase-7-follow-up"></a>
### Phase 7 follow-up and support limits

The [Phase 7 decision](https://github.com/nsb1014/globberator/pull/58#issuecomment-7903365513)
accepts [the revised controls at ad7cc9e](https://github.com/nsb1014/globberator/pull/65#issuecomment-7903346426).
Keep these as ordinary regression tests alongside the legacy capture.

- Rotate the same assembled asset 45° and compare every baked translation
  and rotation key against the rotated straight clip within 0.0001.
  Separately rebuild at 45° and 90° with swing clearance active. After GLB
  reimport, compare each side to the straight control in the mount frame
  at 32 matching phases. Allow at most 0.02 m difference per pair.
- Measure left and right clearance half a cycle apart on the straight and
  turned builds. Keep each pair below 0.02 m. **The original 0.01 m target
  remains unmet.** The straight control already shows about 0.015 m on
  the middle pair with sequential clearance. Defer that target to a
  clearance solver change. Report measured asymmetry by pair whenever
  a benchmark requires mirror symmetry and flag unmet requirements.
- Put an authored foot in the same support schedule as generated legs.
  Verify a nonzero patch area and measure heel, toe, inner and outer
  marker drift through serialized stance. Check slip, ground contact
  and flatness. The solver plants heel, sole and toe. The side markers
  measure motion only. Pressure and friction remain unsupported.

Keep authored root hinge limits and authored support checks on game LODs
out of support claims until verified. Report the heading fallback for
world-frame mounts and uneven bone scales.

**Bounded sliding was unsupported here. Straight slides have since been [built](../rust/docs/rig-controls.md#slide-a-part-along-a-line).** Track implementation and
the required auxiliary bone and export work separately from phase 9.
Retain the following test for future support claims. Bind a part to a slide
range on its host, reimport the baked clip and show it reaches both limits,
stays within them and remains seated throughout playback on every game LOD.
Phase 9 verifies the documented limitation. Keep the frozen briefs intact
and mark any unmet requirement, including the cat's sliding shoulder,
blocked in the [phase 8](#phase-8) results.

Report typed plant and release as assertions on baked contacts. Exclude
protected seam locking, corrective shape export and unverified one-chain
or aerial playback from support claims until demonstrated.

<a id="phase-8"></a>
## Phase 8 · Independent construction benchmarks

**Goal.** Measure how much an agent can accomplish from an unfamiliar brief.
Separate tests of the engine from tests of the instructions an agent receives.

### Development trials for agent review

Run these two pilots separately from the frozen unattended benchmark.
Use development inputs only. Keep the final holdouts unseen and exclude
pilot results from benchmark scores. Follow the [agent review](#agent-review)
workflow and reuse representative parts without expanding to a catalog audit.

- **Mounting.** Use one simple host and seat a library part and a
  project-local part in turn. For each, show a cutaway distinguishing
  exposed geometry from the portion inside the host. Hold the section
  plane fixed and compare one inset, angle or scale adjustment.
- **Shape editing.** Use the reference and candidate reports to locate a
  silhouette mismatch. Identify the contributing region, part and editable
  controls. Compare one edit against the original locked reference at
  the same camera and pose. Show the local discrepancy before and after.

For each comparison, record elapsed time from submitting the edit to
the first usable preview, tool calls and any step where the agent had
to guess. Include the evidence and rank the obstacles by their impact
on diagnosis and correction for the phase 9 handoff.

### Benchmark matrix

| Brief | Construction challenge | Evidence to inspect |
| --- | --- | --- |
| Cat | Skull, flexible trunk and sliding shoulder | Muzzle silhouette, planted paws and scapular travel |
| Elephant | Heavy volumes and articulated trunk | Shoulder load, trunk curl and tip reach |
| Horse | Narrow distal limbs and hoof support | Hock direction, hoof roll and stride timing |
| Frog | Extreme hind-leg folding | Crouch clearance, takeoff and landing |
| Crocodile | Sprawling chains and long tail | Lateral limb sweep and belly clearance |
| Snake | Spatial curve without feet | Rising S-bend, continuous frames and travelling wave |
| Bat | Membranes between fingers and torso | Rail order, fold and stretched wing continuity |
| Octopus | Eight independent flexible chains | Simultaneous curl and independent target reach |
| Spider | Repeated paired chains | Alternating support groups and crossing risk |
| Mantis | Folding grasping limb | Joint limits, grasp timing and self-clearance |
| Jellyfish | Radial, deforming core | Bell pulse, rim continuity and trailing motion |
| Fictional six-legged dragon | Mixed locomotion, horns and wings | Six ground contacts, wing fold and action selection |

### Trial protocol

The rules and briefs were frozen in `docs/benchmarks`, which has been retired. Git history has them.

1. **Freeze rules and inputs before any baseline.** Pin the agent model and
   version, reasoning effort, permitted tools, wall-clock and attempt limits,
   engine revision and library lock. For each brief store a small manifest
   with required features, an action list, reference roles, camera setup,
   scale, and acceptance criteria derived from the brief with declared
   tolerances. Include a text-only case. Use only redistributable fixtures in
   public tests. A rule change starts a new baseline, and its results are
   never compared with the old one.
2. **Run two tracks.** Deterministic engineering fixtures exercise individual
   operations and known faults with the repository test commands. In
   separate trials a fresh agent gets the repository guide, public
   interface, brief and references. Exclude
   completed recipes and previous trial outputs from its starting context.
   Allow reusable components and ordinary recipe edits. Record the first
   geometry choice and the agent's reason. A copied showcase, per-subject
   engine patch or external geometry script marks that trial as assisted.
3. **Score the exact export.** Verify required features and actions in the
   delivered GLB, decoded and played back independently of the editable
   recipe. Score the first unattended run before any human feedback.
   Report corrected or assisted runs in a separate column. Count failures,
   crashes and timeouts in the denominator. Also record build and review
   time, attempts, unsupported controls, external interventions, mesh and
   joint counts, peak memory, export size, LODs, reference discrepancies,
   contact errors and unresolved warnings. Compare the same brief and
   environment across revisions.
4. **Review independently.** Give another reviewer the brief, unlabelled
   clay turntable, aligned reference views and playback at the intended
   camera distance. Ask which features identify the subject, where weight
   transfers fail and which differences matter to gameplay. Record the
   observations before revealing the construction method. Return concrete
   defects for another pass.
5. **Generalise fixes.** Reduce each failure to a minimal synthetic fixture.
   Classify it as missing capability, wrong default, poor discoverability,
   invalid geometry, motion defect, export loss or reviewer disagreement.
   Retest the original and an unrelated subject after the fix. A rerun of a
   known failure is a regression test, not a holdout. Keep failure cases
   separate from default authoring inputs.
6. **Hold out for claims.** Final claims use fresh briefs that stay
   unrevealed until all tuning is finished. Each covers the challenges of
   a matrix row, with changed proportions or joint counts. Run each once
   under the frozen rules.

**Phase 8 closeout (reduced scope).** The reviewable deliverables are the
benchmark harness, the two development pilots, and the existing 12-asset
shared-author roster as a workflow trial. The owner chose not to restart the
interrupted independent baseline. Do not substitute roster results for
independent runs, change the frozen inputs, or run holdouts for this closeout.

Before asking for clearance:

1. Publish a disposition row for all 12 briefs with the known revision,
   tools, evidence links, assistance, and unresolved findings. Mark each
   independent first-run result and holdout result as unavailable or not run.
2. Have the independent team review the exact existing exported roster at
   real speed. Record per-action naturalness, including relevant support and
   body coordination, and assess style consistency across the roster separately.
   Mark what the views do not establish; a passing playback check is not a
   visual pass.
3. After the visual review, try one grounded and one non-grounded motion-only
   edit on copies. Record the before/after, controls used, time to a usable
   preview, and a constraint to preserve for each. Report blocked attempts as
   such. Keep original exports and scores unchanged, and carry actionable
   findings into the handoff rather than hiding failures with per-creature fixes.

This closes the evidence-gathering phase only after independent review and
explicit clearance. It does not establish reliable one-brief delivery,
supported body-plan coverage, or a release success rate. Those claims still
require unassisted first-run evidence and independent GLB action review for
each claimed case, with at least one unseen holdout per distinct challenge
under the frozen protocol above. Keep unverified capabilities out of release
claims. Phase 9 still requires a separate go-ahead.

**Disposition.** Phase 8 is closed under the reduced scope. The independent
[review at `5cf7a7e`](https://github.com/nsb1014/globberator/pull/66#issuecomment-7925060256)
found no closeout blockers and linked the before/after comparisons.
[The evidence](construction-evidence/phase-8.md#reduced-scope-closeout-evidence)
records the 12 brief dispositions and both motion edits. None of the original
roster exports passed all requirements. This is not evidence of reliable
one-brief delivery and does not merge or release the stack.

**Phase 8 harness and carried dispositions.** The series remains frozen as
`astra-medium-2` (`rules.json`, `briefs.json` and `runner.json`, hashed in
`lock.json`; pinned to `gpt-6.3-astra` at `medium`). Scoring decodes the
delivered GLB on its own and holds each required action to the export's
blocking gates, requires an independent reviewer's record to pass, cannot pass
with a requirement listed as blocked, records start and finish outside the
agent's folder, and totals every started run across `first`, `assisted`,
`corrected`, `regression` and `invalid_record` columns
([evidence](construction-evidence/phase-8.md)). The two dev-only pilots reuse
the existing reference tools; the one new command, `mount review`, stays a
pilot until Phase 9 decides whether to keep it, fold it into `render` or drop
it. Holdouts remain outside the repository.

Dispositions carried from earlier phases (no brief is revised to avoid them):

- The absolute 1 cm per-pair clearance symmetry is deferred, not met.
- Sliding attachments and their auxiliary bones are unsupported, a contact
  patch carries no solved load (no pressure or friction), the hinge on an
  authored branch's first joint is not enforced, and the game-LOD foot
  contact recheck covers generated legs only. A brief that needs one reports
  the requirement as `blocked_requirements`.
- `ground_contacts` counts distinct intended support regions over the whole
  cycle of the first locomotion clip, identified by their rest-pose position,
  and reports the concurrent count apart. The first-frame count is a
  diagnostic only, because it rewards moving the loop seam.

<a id="phase-9"></a>
## Phase 9 · Compatibility, performance and release

**Goal.** Verify that the public interface works from a clean installation
and that a user can reproduce, inspect, edit and ship an asset.

1. **Compatibility matrix.** Exercise old and new recipes, local presets,
   legacy showcases, native cores, custom skeletons and partial drafts.
   Check migration twice for idempotence. Compare old and new transforms,
   weights, socket frames, clip names, contact times and sampled playback.
   Explain intentional changes in the migration guide. Reject lossy
   downgrades with the incompatible feature paths.
2. **Performance.** Profile parse, resolution, field sampling, meshing,
   sculpt replay, skinning, motion, baking and review separately. Run small,
   dense and many-appendage cases with one and multiple workers on named
   hardware. Record cold and warm times, peak memory and output size.
   Agree budgets from phase 1 measurements before optimizing. Compare
   medians across repeated runs. Test maximum resolution, invalid inputs,
   cancellation and useful errors under resource limits.
3. **Cross-runtime checks.** Validate GLB structure, accessor bounds, skin
   weights, bind matrices, axis conventions, units and every requested clip.
   Compare independent playback with the Rust sampler. Exercise the optional
   Blender handoff with an untouched import, a deliberate pivot correction
   and a nonzero motion rebake. Preserve authored metadata or report what
   cannot round trip.
4. **Distribution.** Reconcile the [v0.1.1 release tooling](https://github.com/nsb1014/globberator/tree/v0.1.1)
   with main before relying on the viewer or packaging workflow. Build Linux
   and Windows from the same reviewed revision. Test extracted binaries
   outside the checkout, with spaces in paths and no developer environment
   variables. Verify library discovery, CLI/MCP parity, project-local parts,
   blank construction, animated export and offline preview. Check that
   the standalone viewer starts empty, handles missing WebGL and loads
   both single and multiple LODs. Exclude private assets and benchmark runs.
5. **Documentation and recovery.** Update repository and packaged agent
   guides, generated help, MCP examples, schema reference, diagnostics,
   migration notes and the tested support matrix together. Document optional
   dependencies for review videos, validation and editing. Publish checksums,
   exact source revision and known limitations. Retain prior artifacts and
   demonstrate recovery by replaying an unchanged source recipe on the
   previous compatible version.
6. **Verify the agent workflow.** Fix the highest-impact obstacles from
   the development trials. From clean Linux and Windows installations,
   replay the [agent review](#agent-review) cases through both the packaged
   CLI and MCP. Use the same inputs and edits. Verify that each interface
   identifies the same fault and owner, exposes the relevant control,
   produces readable static comparisons and restores the baseline on undo.
   Include the findings, image paths, timings, call counts and remaining
   workarounds in the package verification report.

**Exit tests.** Download the candidate archives and verify checksums.
Repeat the phase 4 construction task and one phase 8 holdout with the
packaged instructions on each target. Restore an earlier project without
overwriting it. Resolve all blocking regressions or explicitly defer the
affected feature and exclude it from the release claims.

## Verification and handoff between phases

Use the existing [test guide](../tests/README.md) and
[evidence index](creature-evidence/README.md). These baseline commands run
from the repository root. Cargo tests require the Rust toolchain. Install
the pinned Node dependencies for independent playback and Khronos checks.

```sh
npm ci --prefix rust/tools
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-cli
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --test library_lock
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --test gates showcases_pass_hard_gates
cargo test --manifest-path rust/Cargo.toml --locked --release --workspace
```

Run targeted unit tests on each change. Run the full workspace and affected
catalog sweeps before a phase closes. Main has no CI workflow; the only
workflow is the release job on the `v0.1.1` tag. Until phase 9 reconciles
release tooling, or a separately scoped PR adds CI, these commands are the
gate and each PR records their output. Keep expensive cross-platform trials
separate from quick edit tests.

| Property | How to decide | Evidence to retain |
| --- | --- | --- |
| Structural correctness | No cycles, dangling bindings, non-finite data or failed required export checks | Resolver diagnostics and validator output |
| Compatibility | Exact IDs, hierarchy and clip selection. Compare numeric outputs using the existing fixture tolerance or a documented calibrated bound | Baseline, maximum delta, units, frame and LOD |
| Geometry and motion | Declared contacts, seams, limits and intended actions survive export | Worst sample and adjacent frames, plus a clean control |
| Reference fidelity | Meet brief-specific tolerances in calibrated views. Review significant unmeasured features separately | Matched views, overlays, confidence and reviewer notes |
| Generality | Build the requested structure using public operations and explain assistance | Starting recipe, edit history, unsupported operations and holdout outcome |
| Performance | Compare with the recorded platform and workload budget | Timings, memory, mesh size and regression explanation |

Before promoting a new heuristic to a blocking gate, demonstrate a known
good case, a deliberately broken pair and a plausible exception. Record
the units, tolerance, source of the threshold and observed false alarms.
For example, coincident geometry may indicate an unwanted fused limb or
an intentionally embedded shoulder. The declared relationship determines
the test. Preserve unresolved warnings in the report even if export passes.

### Reproduce the station boundary

Run this baseline probe in a fresh temporary directory with Python 3 and
the Globberator CLI on PATH. It uses a synthetic joint and sail to isolate
mount behaviour. No showcase assets are required.

```sh
globberator new --template blank --out blank.json
python3 - <<'PY'
import json
from pathlib import Path

recipe = json.loads(Path("blank.json").read_text())
station = dict(id="mid", y=0.63, z=0, w=0.16, h=0.18)
recipe["spine"].insert(1, station)
recipe["rig"]["spine"].insert(1, dict(name="bend", station="mid"))
recipe["parts"] = [{
    "uid": "sail", "part": "prims",
    "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
    "params": {
        "chain": [[0, 0, 0], [0, 0.12, 0], [0, 0.22, 0]],
        "shapes": [{"type": "cone", "a": [0, -0.05, 0],
                    "b": [0, 0.22, 0], "r": [0.07, 0.015]}]
    }
}]
recipe["motion"] = dict(locomotion="axial_lateral", include=["swim"])
Path("control.json").write_text(json.dumps(recipe))
station["x"] = 0.35
Path("offset.json").write_text(json.dumps(recipe))
PY
globberator build control.json --out game --lods 3000
for name in control offset; do
  globberator rig resolve "$name.json" > "$name.graph"
  globberator render "$name.json" --views top,side --size 240x180 --out "$name"
done
python3 - <<'PY'
import json
from pathlib import Path

for name in ("control", "offset"):
    graph = json.loads(Path(name + ".graph").read_text())
    print(name, {b["bone"]: b["rest"] for b in graph["bones"]
                 if b["bone"] in ("bend", "sail")})
print("Identical top renders", Path("control/top.png").read_bytes()
      == Path("offset/top.png").read_bytes())
PY
```

At baseline the control exports a swim clip and the two rest positions
match across variants. The top renders are identical. The `rest` values
are root-relative, not parent-relative or world positions. During phase 1
expect a `recipe.ignoredField` warning at `/spine/1/x` with unchanged
output. In phase 2 set `"version": 2`
on the offset case. Assert the world bind delta, the evaluated mount and the
changed silhouette independently, as the integration slice specifies. Compare
decoded mask pixels for the long-term test so PNG encoder changes cannot
masquerade as a geometric correction.

### First implementation PR

Start with phase 1 items 1–3. Pin the current outputs as legacy controls,
then switch the shared default to the motion-free blank and document it.
Test the CLI and MCP with and without a template flag, and parse the
exported GLB. Keep geometry algorithms untouched so any unexpected change
is easy to isolate. Follow with warn-only diagnostics, the examples and the
frozen benchmark rules before beginning the frame evaluator.
