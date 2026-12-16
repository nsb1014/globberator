# Composing a rig and motion from the part library

**Proposal for the bundled Rust engine and its Blender handoff.** The names
and JSON below describe proposed interfaces. Existing recipes keep their
current behavior. This document adds no commands or runtime support.

An agent should be able to replace a foot, change a limb's proportions or
add a pair of legs and find out which actions still work before baking a
mesh. The library supplies the mechanics. The agent chooses the silhouette,
appendage roles and performance. Complete creatures serve as integration
tests. Adding a species should require no dispatch on its name.

## Start with one edit

Consider a four-legged grazer with a digitigrade chain on each side. The
agent wants to try a hoof. Today a family hint can influence an authored
chain, and a catalog foot can already supply measured contacts. Choosing
`leg_digitigrade` as a hint does **not** construct its sculpt and skeleton
together. The [native tip inventory](../rust/docs/native-tip-rig.md)
identifies exactly which constructors and variant bindings are missing.

1. Ask the catalog which tips fit the distal socket, filtered by ground
   support and verified range of motion. Return unsupported combinations
   with reasons on request.
2. Preview a paired tip replacement. Show the changed joints, contact
   source, lost actions and review work before committing the edit.
3. Resolve both sides and measure the fitted soles. A hoof without a toe
   hinge can roll over its support edge. It cannot curl an independent toe.
4. Replan stance and swing using the new effective leg length. Render
   contact, loading, push-off and recovery. Keep the previous recipe if
   either side fails.
5. Reuse the same operation on a six-legged walker. The planner must
   reconsider all supports even when only one pair changed.

The first milestone is a measured answer to whether this combination
works. No catalog pairing becomes supported merely by appearing here.

## Data ownership and build order

Keep the [recipe](architecture.md) as the only editable build input. The
Rust and Blender recipe formats remain separate. A resolved graph is
derived, versioned build data that can be discarded and regenerated.

| Owner | Input → output | Responsibility |
| --- | --- | --- |
| `gb-core` | Recipe and catalog identifiers → typed IDs, frames, units and diagnostics | Shared value types, no solver or Blender dependencies |
| `gb-parts` | Family, controls and variant → evaluated part | Produce geometry, rest joints, local sockets, skin regions and landmarks from the same evaluation |
| `gb-rig` | Instances and evaluated parts → resolved anatomy → layout and skinned asset | Resolve attachment frames, bind chains and measure mesh-dependent contacts |
| `gb-motion` | Resolved anatomy, rig and clip intent → motion plan and sampled tracks | Select compatible actions, plan support, solve poses and record control usage |
| `gb-tools` | Recipe operations and build results → queries, diffs, reports and renders | Give CLI and MCP the same resolver and diagnostic codes |
| `gb-gltf` and Blender importer | Baked asset and optional rig description → editable scene | Preserve the existing GLB interchange and verify the untouched baseline |

### Attachment and joint contracts

Give each family a versioned declaration alongside its existing catalog
data. Adapt proven generators first. An unevaluated family can advertise a
candidate socket but cannot promise an action.

| Record | Required information |
| --- | --- |
| Instance | Stable recipe UID, side, family revision, evaluated variant and owner |
| Socket | Semantic ID, accepted roles, capacity, local origin, forward/up axes, mirror rule and fit limits |
| Chain | Ordered joint IDs, local pivots, bend axes, angular limits, preferred pole, terminal frame, skin regions and supported solver |
| Effector | Owning chain, supported actions, contact provenance, support points or hinge axes and valid control ranges |
| Evidence | Family and variant, mount class, parameter range, test revision, checks passed and outstanding review |

Use a rooted ownership tree for transforms. Store mirror pairing, shared
membrane supports and motion dependencies as separate typed edges. A
surface may follow several bones while each bone has one parent. Reject
ownership cycles, duplicate identities, overfilled sockets and degenerate
frames. Never infer a left/right pair solely from spatial proximity.

Derive semantic IDs from instance UID, side and local feature key, independent
of array order and exported bone index. Preserve existing names through an
ID-to-bone map. A segment-count change must report removed IDs and orphaned
overlays. Require explicit remapping before applying affected tracks.

Resolve in two passes to avoid a dependency cycle.

1. **Before meshing**, expand mirrors once, evaluate the selected variant,
   then traverse hosts before children. Compose the host socket with the
   requested offset and inverse child mount frame. Reflect position and
   hinge direction consistently and rebuild a right-handed basis. Keep
   anatomical axes separately from the engine's world-aligned rest bones.
   Validate reach, role, limits and reference integrity. Mark mesh evidence
   pending. An unsupported variant cannot fall back to an unrelated chain.
2. **After skinning**, resolve the selected contact mode, sample actual
   exposed surfaces and check skin ownership at seams. Preserve the
   distinction between terminal samples, `tipMesh` and `anatomical` markers.
   Report discrepancies without silently replacing authored landmarks.
   Recheck contacts on the deformed mesh after baking.

Cache local evaluations by family revision, normalized controls and variant.
A socket change invalidates descendant world frames. A geometry change also
invalidates fused skin, nearby contacts and fit evidence. Any support change
invalidates the whole gait plan. Start with full rebuilds after edits and
only enable reuse where a clean rebuild yields equivalent results.

## What the agent can discover

Extend existing catalog, describe, animation and inspect operations in
`gb-tools`. Expose three queries through both CLI and MCP. Compatibility
lists candidates for a socket. Resolution previews an edit against a recipe
revision. Motion planning explains each available or blocked action.
Applying an edit through the recipe operation layer checks the revision
again and commits the complete edit atomically.

Example provisional response after a tip change, before meshing:

```json
{
  "schemaVersion": 1,
  "instance": "hind/L/tip",
  "family": "foot_hoof",
  "actions": {
    "walk": {"state": "pending", "requires": ["measuredSupport"]},
    "toeCurl": {"state": "blocked", "reason": "missingHinge"}
  },
  "diagnostics": [{
    "code": "support.pending",
    "path": "/limbs/1/tip/contactMode",
    "selected": "tipMesh",
    "next": "Build the fitted mesh and inspect the sole."
  }]
}
```

Track evidence per combination and action. Distinguish geometry evaluated,
mounted, bound, exercised through joint limits, integrated into a clip and
reviewed after export. A successful neutral proxy test counts only for
the stages it exercised. Extend the [catalog audit](../rust/docs/catalog-audit.md)
with these columns. A changed topology invalidates prior motion evidence.

### Make motion dispatch observable

Today [clip selection](../rust/crates/gb-motion/src/quadruped.rs) treats
entries with `base` or `tracks` as authored. A stock walk can therefore
run while fields intended for the quadruped fallback go unused.

Generate a per-clip plan before recording. List selected engine and reason,
resolved timing and speed in physical units, defaults, clamps, overrides
and unused JSON paths. Each engine must account for the controls it
actually consumes. Include the same plan in the build report.

- Preserve existing dispatch for old recipes. Warn on unused inputs and
  offer a strict check that fails before baking.
- For opt-in composition, fail on unconsumed controls or an unsupported
  explicit engine. Suggest a supported alternative with its required fields.
- Preserve [authored tracks and overlays](../rust/docs/motion-controls.md).
  Report overlapping writes to a joint and channel. Resolve them only with
  an explicit blend rule or priority. Reserve scene travel for root motion.

## Whole-body movement

Build on the [animator and IK solvers](../rust/crates/gb-motion/src/anim/solve.rs).
Separate the support schedule from the body trajectory so each can be
inspected or replaced independently.

1. Collect load-bearing effectors for this action. Exclude grasping arms
   and folded wings unless explicitly assigned support. Estimate segment
   mass from volumes with optional overrides and label estimates.
2. Plan footfalls from reachable stride, speed, duty factor and placement
   around the trunk. Score candidate phases for reach, interference and
   support continuity. For slow walks, estimate the projected mass center
   against the active support region. Dynamic gaits need separate criteria.
   If no schedule fits, report the limiting limb and feasible speed range
   where known. Never silently drop a support.
3. Solve lateral weight transfer, loading and push-off before limb IK.
   Derive pelvis and thorax rotation, girdle travel, spine bending and head
   stabilization from support changes and permitted joint ranges. A rigid
   shell and a flexible back should respond differently to the same steps.
4. Solve limb chains against planted targets in travel space. Roll feet
   over the selected support points and drive available digits. Bound
   body/IK correction iterations and report residual reach and slip.
5. Layer appendage motion by role. Give wing folds, fin waves and grasp
   controls explicit channel ownership. Limit secondary chains by segment
   length, angular speed, cumulative tip excursion and surface clearance.
   Recheck stance after overlays and compare loop velocities as well as poses.

For quick review, render a low-resolution stride with the support region,
mass estimate and planted targets overlaid. Pair it with normal-speed side
and oblique playback. Extend [inspect](../rust/docs/inspect.md) with
phase-indexed plots of pelvis travel divided by leg length, thorax/pelvis
rotation, shoulder excursion, foot drift after root compensation and
tail clearance. Report the affected frame, side, units and reference range.
Use measured references or explicit design bounds for style warnings.
A clean contact report alone cannot establish a convincing walk.

## Handoff and rollout

Keep the [verified handoff](local-handoff.md) intact. A future optional
sidecar maps semantic IDs to GLB joints, records units, axes, poles,
constraints, contact events and clip timing, and includes the GLB digest.
Reject mismatched sidecars for control generation. Plain GLB import remains
available. Create optional IK, foot-roll, spine and appendage controls in
a separate editable copy after baseline verification. With controls at
defaults, compare sampled world transforms and deformed landmarks against
the imported actions before allowing a rebake.

| Increment | Exit test |
| --- | --- |
| 1. Inventory and dispatch reports | Existing Beagle, moth and ray outputs retain their rigs and clips. A walk containing an unused period reports its exact path. Strict mode rejects it. |
| 2. One native limb and interchangeable tips | Exercise one jointed leg at minimum, default and maximum supported controls. Swap two compatible feet, mirror them and verify rest frames, skin, contact and posed clearance. A reversed hinge and a missing landmark must fail the relevant check. |
| 3. Support-aware walk | Compare a four-legged grazer and a six-legged walker. Change one pair's length and recompute timing. Freeze the trunk of the flexible fixture while retaining planted feet. Its motion review must flag stiffness. Preserve the rigid-shell control. |
| 4. Broader composition | Replace a pincer with a rigid tip and withdraw grasp. Exercise asymmetric supports, a segmented tail and a folding wing. Reject stale tracks after a segment deletion. Compare incremental and clean builds. |
| 5. Editable handoff | Reimport a baked GLB without a sidecar, detect a stale sidecar, then verify neutral controls and a rebaked action in Blender. |

Ship each increment behind explicit selection until fixture results,
diagnostics and visual review support changing defaults. Keep unsupported
families discoverable with their missing requirements. The first useful
delivery is the audit and usage report, even before a new solver ships.
