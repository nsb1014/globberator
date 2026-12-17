# PR #55 acceptance audit

This audit follows the [reviewed plan](../rust-creature-implementation-plan.md),
including its stage exits, and the [review thread](https://github.com/nsb1014/globberator/pull/55).
This continuation starts at [7ba1c9f](https://github.com/nsb1014/globberator/commit/7ba1c9f). The earlier 96f1950 controls remain the binary compatibility baseline.
Use the [evidence index](README.md) for measured runs and reproduction.
Rust owns construction through export and reimport. Blender is an optional
downstream editing path.

**Implemented** means the specified path exists with a focused check for
the stated scope. **Partial** identifies an implemented subset and its
remaining gap. **Unverified** means there is insufficient evidence to accept
the claim. The earlier review's acceptance of documented limitations does
not establish those capabilities. Finite vertices, an available action,
mechanical behavior and visual approval are four separate questions.

## 1 · Catalog and evidence

| Criterion | Assessment | Code and evidence |
| --- | --- | --- |
| Account for every locked family, reject a missing or unsupported claim | Implemented | [evidence.rs](../../rust/crates/gb-tools/src/evidence.rs) verifies lock file digests, IDs, actual slot kinds, generator status and exact counts of 269 surfaces, 40 tips, 15 limbs and four cores. The audit fails on a missing constructor or reference fixture. |
| Defaults, extremes, discrete choices, variants, seeded combinations | Implemented for declared samples | The matrix records controls, snapped choices, resolved variant and case kind. Four combinations per family use seed 55. An empty assignment no longer adds a duplicate variant test. Arbitrary combinations outside the sample remain unverified. |
| Test each advertised tip class and each native terminal, with real negatives | Implemented for reference hosts | [Placement regression](../../rust/crates/gb-tools/tests/catalog_attachment.rs) checks 47 distinct tip/socket claims across 472 sampled mirrored placements plus 11 terminal probes, 483 placement rows in total. Both sides must have geometry owned by the fitted tip or terminal. The procedural paw supplies heel and toe before meshing. Native terminal probes reject the incompatible class. Surface and native slot cases use real layouts. |
| Separate geometry, attachment, binding, articulation, behavior and export | Partial | [Native probes](../../rust/crates/gb-tools/src/evidence/native.rs) require a moving weighted channel and compare dense exported vertices to the in-memory pose at nine times. The matrix keeps behavioral tolerances untested, some static stages inapplicable, and records pending work. The matrix does not certify deformation on arbitrary hosts or give each surface and tip an animated export. |
| Key by engine, lock, family, variant and socket | Partial | [Build digest](../../rust/crates/gb-tools/build.rs), lock hash and family hash invalidate discovery evidence. Socket-specific placement rows include variants and controls. Search can require a socket and stage. Top-level stage results are fixture summaries. CLI and MCP can restrict searches to an exact control assignment, resolved variant and socket. Untested values have no verified hit. There is no interpolation or certification of entire ranges. Generation never depends on the ledger. |

## 2 · Composition, identity and ownership

| Criterion | Assessment | Code and evidence |
| --- | --- | --- |
| One versioned anatomy from the recipe, stable UID, side and feature mapping | Implemented for resolved layouts | [Graph](../../rust/crates/gb-rig/src/graph.rs) and [layout](../../rust/crates/gb-rig/src/layout.rs) record physical instances while constructing the actual rig. Full assembly and previews share layout. Each feature records its exported bone. Full rebuilds avoid partial-cache divergence. |
| Parents first, one mirror expansion, valid frames, cycles, duplicate IDs and incompatible sockets | Implemented for supported mounts | Layout, [invariants](../../rust/crates/gb-rig/src/invariants.rs), and [resolver tests](../../rust/crates/gb-tools/src/resolve.rs) check dependencies, paired attachments, reflection, reversed hinges, missing markers, parent order and invalid edits. Core sockets have their own owner and outward normal. A universal arbitrary socket graph remains unverified. |
| Separate attachment axes, shared skin and behavioral dependencies from transform parents | Partial | Placed frames, joint axes, skin influences, membrane supports and channel ownership remain separate from the single parent. The instance graph now includes catalog seating points and axes, and lists direct-mesh support bones separately. Edit previews report changed attachments. [Mixed-body tests](../../rust/crates/gb-tools/tests/mixed_body.rs) cover an off-axis unpaired parent, a nested child on a pulsing rim and interference from adjacent clay. The graph does not enumerate every deformation and behavioral dependency. |
| Preserve seam provenance and verify ownership after union and skinning | Partial | Primitive ownership, weights, rest-fusion diagnostics, direct mesh checks and representative fits exist. [Reimported boundary measurements](../../rust/crates/gb-tools/src/seams.rs) group edges by dominant bone pair and locate the largest changes at nine catalog poses or 17 playback poses. This misses same-owner joins, separate shells and continuity between samples. Full clay provenance remains unverified. |
| Contact source, fitted disagreement and post-bake recheck | Partial | [Skin fitting](../../rust/crates/gb-rig/src/asset.rs), [LOD measurements](../../rust/crates/gb-game/src/contacts.rs) and [exported contacts](../../rust/crates/gb-tools/src/behavior/ground.rs) distinguish the selected source, marker behavior and simplified skin. LOD sampling uses the baked arrays. Marker checks use the actual GLB. Missing dominant vertices and gaps require review. |
| Revision-bound atomic edits, changed joints, invalidated bindings, actions and gait | Implemented for documented operations | [Topology transactions](../../rust/docs/topology-edits.md) use normalized recipe, lock and engine revisions. The candidate resolves both sides, reports invalid paths and lost actions, and records selected clips again before a new output can be created. Tests exercise a paired swap, an added pair, swapped core, cycles, orphan tracks and paired children. |

## 3–4 · All nineteen constructors

[Native limb resolution and sculpting](../../rust/crates/gb-parts/src/native.rs)
and [non-axial cores](../../rust/crates/gb-rig/src/core_body.rs) build actual
geometry and supports. See [limb tests](../../rust/crates/gb-tools/tests/native_limbs.rs),
[export checks](../../rust/crates/gb-tools/tests/native_export.rs) and
[core tests](../../rust/crates/gb-tools/tests/native_cores.rs).
Construction and the tested action are implemented for each row. **Functional
validation of the complete row is partial** unless qualified below.
The boundary sweep samples four poses per file. Only the separate default
probes measure weighted animation and compare the reimport to the Rust skin.

| Family | Implemented exercise | Unverified or partial |
| --- | --- | --- |
| leg_digitigrade | Hock geometry, mirrored joints, procedural paw and exchanged hoof walk with fitted markers | Loaded recovery across all feet |
| leg_plantigrade | Plantigrade chain, terminal compatibility, paired walk | Full-sole loading and weight transfer |
| leg_bird | Thin feet with finer grid, paired walk | Toe loading at every scale and stance |
| leg_jumping | Folded chain, paired walk | Compression and recovery under load |
| leg_sprawling | Lateral stance, paired walk | Ground reaction and lateral recovery |
| leg_arthropod | Rigid sections, direct mesh binding and walk | Segment rigidity and clearance at all extremes |
| arm_grasping | Reach, articulated tip grip and loss of grasp after a swap | Independent digit contacts, object retention and release |
| pincer_limb | Asymmetric integrated jaw, mirrored weighted grasp tracks | Loaded closure, release and collision with an object |
| avian_swim_flipper | Paddling profile, weighted swim stroke | Stroke propulsion and full blade continuity |
| bat_flight_wing | Direct membrane bindings and fly cycle | Extreme folding, membrane strain and self-contact |
| wing_feathered | Weighted feathers and fly cycle | Fold extremes and feather intersections |
| arm_hydrostatic | Distributed curl and return on fitted spans | Constant volume and child tracking through all poses |
| seahorse_grasping_tail | Fitted curvature and animated curl | Load-bearing grasp and release |
| tail_flexible | Segment changes and animated curl | Full arch and child-socket stability |
| tail_segmented | Segmented sculpt and animated curl | Rigid plate distortion bounds through arch and curl |
| bell_radial | Rim supports, mirrored mounting, and tracking of a nested weighted detail through nine pulse samples | Every attached child through a complete pulse |
| sea_star_rayed_core | Separate ray owners and staggered crawl | Dynamic contact and attached-child deformations across all rays |
| urchin_test | Rigid central support, outward plates and idle | Orientation across arbitrary socket combinations |
| ray_continuous_pectoral_disc | Opposing pectoral supports, swim and weighted reimport | Continuous centerline strain bounds, including edges with the same dominant owner |

The reviewed first-leg exit uses the **procedural** paw override. The
catalog card and a chain family hint are insufficient proof of a native
constructor. A row's sampled export does not establish every combination
of asymmetric mounts and controls. Family-level commits predate this
continuation. The new evidence is grouped by stage, with individual
results per family rather than nineteen independent historical checkpoints.

## 5 · Dispatch and coordinated movement

| Criterion | Assessment | Code and evidence |
| --- | --- | --- |
| Explain stock, authored and fallback selection, defaults, clamps, overrides, unused paths | Partial | [Dispatch](../../rust/crates/gb-motion/src/dispatch.rs) selects inputs for preview and recording. [Bone tracks](../../rust/crates/gb-motion/tests/bone_tracks.rs) compare the original stock walk with an unused period and strict rejection. [Planning](../../rust/crates/gb-motion/tests/planning.rs) checks custom timing, gait overrides, nested typos, fallback timing and infeasible offsets. The style parser records ignored paths at numeric conversion, including malformed nested offsets. Some fallback options still use accepted-field lists. Full recording of every engine read and default, and predicted timing of every transition, remain incomplete. |
| Baseline biped and quadruped, opt-in deterministic four and six | Implemented for the controls | [Walk checks](../../rust/tools/verify_walks.py) pin binary data, duration and channels from 96f1950, compare full dense files with one and two Rayon threads, then check game exports. The two-legged case keeps the original lateral shift. [Whole body tests](../../rust/crates/gb-tools/tests/whole_body.rs) exercise a length change on one pair and compare phase and planted positions. |
| Role-filtered supports, reach, fitted mass, explicit override | Implemented for walkers | [Rig](../../rust/crates/gb-motion/src/anim/rig.rs) and [planner](../../rust/crates/gb-motion/src/anim/gait.rs) use ground-leg roles, fitted contacts, joint-aware reach and a signed-volume centroid. The source distinguishes a user override, uniform density and a hub fallback. Density variation and deforming mass distribution remain unverified. |
| Choose order, duty and stride, score support and interference, explain failures | Implemented for straight walks with at least three supports | Deterministic candidates use stance reach, speed, phase preferences, contact radius and overlap. The schedule includes the limiting limb and reason, worst phase and whether speed was reduced. Strict mode rejects infeasibility. Partial phase overrides constrain order and spacing between authored anchors. Search is bounded and cannot establish global optimality. |
| Separate slow and dynamic criteria | Partial | Slow support uses a three-contact region. Dynamic phases use a predicted capture region, time-discounted touchdown patches, gravity in the resolved units and two contacts. [Independent reimport](../../rust/crates/gb-tools/src/behavior/ground.rs) measures actual marker hulls and travel. The Froude switch and tolerances are engineering assumptions. There is no contact-force, terrain, friction or disturbance-recovery proof. |
| Plan lateral transfer, loading, propulsion, pelvis, thorax, spine, girdles and head before IK | Partial | [Animator](../../rust/crates/gb-motion/src/anim/animator.rs) coordinates phase-dependent transfer, trunk response and head compensation. The solver is kinematic. Load and propulsion are timing and pose cues. They do not establish ground reaction forces or species-specific realism. |
| Solve in travel space with contact roll, bounded correction and interference prevention | Partial | [Clearance](../../rust/crates/gb-motion/src/anim/clearance.rs) refines contact reach and swing paths in stable ID order with a four-pass budget. Seeded crossings exercise between-key checks. Tapered capsules allow existing proximal fusion. The solver carries forward the previous swivel choices and starts responding before same-side knees touch. Reported overlap uses the original radii. The six-leg regression now requires both sampled endpoint and swept penetration below 0.00001 recipe units. Opposite knees now qualify for correction when their capsules conflict. The brisk regression checks planted error and swept overlap. The [skin trials](skin-trials.jsonl) show how weight changes can reintroduce interference. A [dense Beagle check](../../rust/crates/gb-tools/tests/foreleg_clearance.rs) separates the two opposite-arm patches at 48 poses despite far-side ray exits. Full skin intersection avoidance and universal toe articulation remain unverified. |
| Channel ownership, bounded secondary motion, recheck feet and seams | Partial | [Secondary motion](../../rust/crates/gb-motion/src/anim/record/secondary.rs) reserves protected channels and ancestors and tries bounded gains against excursion, joint speed, added seam velocity, length and clearance. [Recorder](../../rust/crates/gb-motion/src/anim/record.rs) reports the selected blend, cause, and support residuals. Tails, free appendages and folded wings follow local support timing. Clearance evaluation also checks links carried by rotating ancestors. This applies to coordinated walking. Arbitrary hand-authored overlay combinations and universal velocity continuity remain unverified. |

## 6 · Agent workflow

| Operation | Assessment | Evidence |
| --- | --- | --- |
| Search and describe | Implemented for role, socket and stage | [Shared commands](../../rust/crates/gb-tools/src/cmd.rs) and [MCP](../../rust/crates/gb-cli/src/mcp.rs) expose evidence lookup with staleness checks. A proxy attachment still needs inspection on the target host. |
| Rig resolve and inspect | Implemented for the documented edit grammar | [Guide](../../rust/docs/creature-assembly.md), [edit previews](../../rust/docs/topology-edits.md) and [inspection](../../rust/crates/gb-tools/src/rig_inspect.rs) expose ownership, fits, limits, weight views and contacts. MCP tests cover valid and invalid paired edits and candidate creation. |
| Animations list and bake | Partial | [Discovery](../../rust/crates/gb-tools/src/animations.rs) separates ready studies from available, provisional and blocked actions and handles non-axial bodies. Classification uses support roles and profiles. Availability alone does not validate behavior or every possible mixed body plan. |
| Motion plan, inspect and check | Implemented for documented paths | Read the selected engine and schedule before recording, and the diagnostic report and [playback](../../rust/crates/gb-tools/src/playback.rs) after serialization. Both front ends dispatch to the same Rust functions. |
| Diagnostics and guidance | Partial | Structured diagnostics carry affected IDs, paths, severity and repair advice for topology and selected motion problems. Some legacy errors remain strings. No claim of universal agent recovery without human visual review. |

## 7 · Exported behavior and calibrated faults

| Criterion | Assessment | Evidence |
| --- | --- | --- |
| Reimport overlays, phase plots, multiview and normal-speed review | Implemented for selected clips | [Inspection instructions](../../rust/docs/inspect.md) describe support and mass overlays, plots, side and oblique views. Proxy mass is identified. Comparison footage covers the matched template walk. The [additional sheets](visual-review.md) cover six legs, moth, ray, bell with rim children and a pincer. Other families lack equivalent visual evidence. |
| Slip, penetration, support and clearance | Partial | Ground samples reconstruct root motion once, handle event wrap and use rolling markers. LOD checks measure surface height independently. Planner clearance, clipping and reimported marker checks are distinct. Continuous triangle-level self-intersection remains unverified. |
| Relative torso motion, shoulder travel, pelvic and chest rotation, flexion, acceleration, chain amplification, endpoint and velocity gaps | Implemented as sampled measurements | [Behavior analysis](../../rust/crates/gb-tools/src/behavior.rs) reports times, units, reference availability and findings. Rotation samples and the velocity estimates do not constitute continuous derivative bounds. |
| Structural failures within the five gates | Partial | [Validation](../../rust/crates/gb-tools/src/validate.rs) checks nonfinite accessors, weights and indices. [Gates](../../rust/crates/gb-tools/src/gates.rs) check markers and parenting, loop translation, rotation and scale, foot contacts, connectivity and reproducibility. [Limits](../../rust/crates/gb-tools/src/behavior/limits.rs) sample explicit limb bends. Full family-derived or axial twist limits, topology through arbitrary deformations and every legacy finding's individual classification remain incomplete. |
| Frozen flexible trunk with planted feet and rigid control | Implemented for the seeded export | [Fault tests](../../rust/crates/gb-tools/tests/behavior.rs) change the exported poses, retarget feet and check the rigid control independently of gait code. Flexibility is explicit. A stiffness flag is advisory. |
| Lengthen one pair and replan | Implemented for four and six legs | Whole body integration verifies timing and offsets change and samples contact through the revised walk. |
| Reverse a hinge, delete a required marker, orphan a track after segment removal | Implemented for seeded dependencies | Rig invariants test local hinge reflection and missing contact, the resolver checks missing bones and chains, and the export test removes a required socket. |
| Tail excess and a velocity seam with matching endpoints | Implemented for seeded cases | The exported Beagle faults locate the affected chain and frame. The angular velocity screen separately compares signed rotation rates across the seam, using the first and last intervals of the reimport. Equal pose endpoints alone cannot detect the velocity defect. |
| Calibrate against good and faulty motion before adding blockers | Partial | The [four paired controls](contact-calibration.json) separate the largest seeded slip and penetration pulses. The screen flagged five of eight isolated 10% pulses and all eight 20% pulses. The [angular calibration](angular-seam-calibration.json) injects a 0.55 radian twist at the penultimate key on Beagle, moth and ray. Eight other unmodified Beagle nodes raised angular warnings. The flexible trunk and tail amplitude faults use Beagle. Multiple species, reference-derived style ranges and a separating margin over the full population are unverified. New physical and plausibility screens stay advisory. The pre-existing foot gate remains in force. |

## 8 · Delivery and optional editing

| Criterion | Assessment | Evidence |
| --- | --- | --- |
| Locked build, catalog, deterministic game export, LODs, UVs, baked maps and expected clips | Implemented for regression fixtures | [Game pipeline](../../rust/crates/gb-tools/src/pipeline.rs) and [showcase gates](../../rust/crates/gb-tools/tests/gates.rs) cover Beagle, moth and ray. Warnings survive successful checks. See the evidence index for the current run. The combined-control sweep produces dense exports. [Default game probes](native-game.jsonl) separately exercise UVs, skin accessors, embedded PBR maps and reimported poses on all three detail levels. The urchin needed a larger atlas and a revised middle triangle budget. Full game builds at every boundary remain unverified. |
| Preserve the editable baseline, versioned rig metadata, units, axes, poles and contact events | Implemented for optional handoff | [Metadata](../../rust/crates/gb-tools/src/resolve.rs) and [handoff documentation](../local-handoff.md) describe dense metadata, the game opt-in, the unchanged source and edited copy. Default game files omit optional control metadata. |
| Exact extras preservation, invalid control metadata, neutral and nonzero rebakes | Partial | [Local handoff](../../tests/local_handoff.py) and [walk edit](../../tests/fk_handoff.py) exercise import, verification, an isolated rotation and preservation of unrelated branches and idle. Current executed cases are listed separately. No all-family Blender round-trip claim. |

The reviewed serial delivery decision supersedes the proposed separate PRs.
The existing PR remains open. Review these results by subsystem and fixture.
The missing physical references, general seam proof, continuous collision
bounds and broad visual validation prevent an unconditional completion claim.
