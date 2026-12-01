# Animation

Every creature animates procedurally from its rig, and the motion is baked into standard animation clips. Exported GLB files carry a skinned mesh and its clips, so they import directly into game engines and tools that read glTF. You can also select clips from the animation library for a finished creature.

For one requested action, go to [Animation library](#animation-library). For an anatomy-to-clip lookup, see [Application coverage](#application-coverage).

## Procedural motion

`globberator/animator.py` plans footprints for 0 to 8 or more legs:
- **Legs:** FABRIK IK, with standing clearance chosen from leg reach and stride. Upright walks use the fitted ground-facing sole surface to center the footprint beneath the pelvis. Runs center the loaded rolling contact at midstance. Heel strike and toe-off contribute different ankle offsets when the solver checks reach. Crowded point-footed limbs spread their footprints fore and aft within reach so each recovering claw can clear its neighbor. The torso is posed first, then the limbs.
- **Body:** spine, neck and tail motion, plus part behaviors: eyes look and blink, jaws open, ears flop, wings flap. The legless gait keeps spine undulation. During a moving walk/run change, the animator carries the current footprint and stride phase forward and blends the pelvis and arm motion. Selecting a gait from rest still starts its own clip.
- **Wings:** on the ground, wing chains rest folded flat against the flank, and only a flap action (`roar`, `hop`) spreads and beats them, with the downstroke eased so the wing stays above the ground.
- **Arms:** an optional arm swings opposite the nearest support limb on its side. The stride sets its timing. Its fitted shoulder, resting arm direction and bend limits govern the sweep. For an upright runner with a two-span arm, the elbow flexes through the stride and the shoulder swings the arm across its neutral position in the torso frame. The solver checks clearance along the chain as well as at the wrist.
- **Chains:** one segment is a rigid span, two segments use a single bend, and longer chains follow their authored bend directions.

The animator reads each part's `motion` data (see [recipes-and-parts.md](recipes-and-parts.md)):
- **Joint ranges.** Every inner joint stays within its part's `bend_deg`, or the limb's `bend_limits` in the recipe. A limited joint that would move the end of the limb is made up for by another joint and a swing at the root. The stride and body height are planned from the reach the limits allow.
- **Rest states.** A limb takes its part's pose for the state: wings `stowed` on the ground and in water, bird legs tucked in the `air`. Rigid wing parts whose stand state is stowed turn as one piece to lie back along the body, and spread for a flap action.
- **Foot roll.** Feet roll by their `stance` and `contacts`. A plantigrade foot lands on its heel with the toe raised, rolls flat, then lifts the heel and turns on its toe. Digitigrade and unguligrade feet stay flat until they turn on the toe. Fitted digitigrade pads use their lowest surface through toe-off. A stationary one-legged hop extends against its plant and flexes the knee again in flight and on landing.
- **Hinged pieces.** Each hinge moves by its role. Jaws open for mouth actions, grips for grasping, and fins stroke while moving. Spines fold down at speed, gills breathe and lures twitch.

Which clips a creature gets depends on its rig and its recipe's `locomotion` profile:

| Rig or profile | Clips |
| --- | --- |
| Solid or skin rigs | `idle`, `walk`, `run`, `roar`; `wave` requires an arm and `hop` requires support limbs. Legless rigs slither. |
| Metaball rigs | `idle`; support limbs enable `walk`, `run` and `hop`, arms enable `wave`, and a moving mouth enables `roar`. |
| Arms, articulated graspers, articulated mouths | Enable `reach`, `grasp`, and `bite`, respectively, across construction modes. |
| `crawl` | `crawl` |
| `axial_vertical`, `axial_lateral`, and `paddling` with paddles | `swim` (with metaball construction, also `swim_turn`) |
| `flight` with wings or flapping parts | `fly`, `glide` (with metaball construction, also the fly and glide transitions) |

`globberator/baker.py` bakes each clip to an action on its own NLA track, so every exporter carries all clips. Walk clips are baked in place, and the build report records root travel.

The air clips (`fly`, `glide` and their transitions) are airborne: they are baked with the body raised just enough that the lowest point of the fly and glide cycles clears the ground by 2% of the wing span.

```sh
python3 pf.py animate RECIPE --review REVIEW.json --clip walk --out walk.mp4    # also --view, --seconds, --inplace
python3 pf.py turntable RECIPE --review REVIEW.json --out turntable.mp4
```

### Review part motion and the shared gait

Use the isolated elbow, foot, pincer and wing fixtures to inspect the skinned part through a single motion. Use the three matched bipeds to compare the same run with different arms. For a forelimb that supports body weight, the knuckle-walk fixture tracks the actual fingers through stance and lift. The review report includes the fixture commands, tolerances and side and oblique views. [Phase F motion review](../research/phase_f/README.md)

### Verify an exported walk

```sh
python3 pf.py build RECIPE --review REVIEW.json --out out/asset/export --formats glb --contacts
python3 tests/blender/export_contact.py -- out/asset/export/CREATURE.glb
```

`--contacts` adds stance timing to the build report. The check finds rigidly weighted sole vertices in the reimported mesh, measures their height and world-space drift during stance, and requires each foot to lift.

## Directional, turning and path clips

Legged creatures can bake extra locomotion clips for game movement. Like the other extras, they're added alongside the regular clips.

```sh
python3 pf.py build RECIPE --review REVIEW.json --out DIR --directions 8 --turns
python3 pf.py build RECIPE --review REVIEW.json --out DIR --path "0,1.5 1.5,3 3,3" [--path-clip run] [--terrain ground.obj]
python3 pf.py animate RECIPE --review REVIEW.json --clip walk_back_left --out strafe.mp4
python3 pf.py animate RECIPE --review REVIEW.json --clip turn_left_90 --view top --out turn.mp4
python3 pf.py animate RECIPE --review REVIEW.json --clip walk --path path.json --view top --out path.mp4
```

| Clips | Flag | Kind |
| --- | --- | --- |
| `walk_back`, `walk_left`, `walk_right` and the same for `run` | `--directions 4` | Loops, in place with root travel, facing forward the whole time |
| The above plus `walk_fwd_left`, `walk_fwd_right`, `walk_back_left`, `walk_back_right` and the same for `run` | `--directions 8` | Loops, as above |
| `walk_turn_left`, `walk_turn_right`, `run_turn_left`, `run_turn_right` | `--turns` | Loops that curve while travelling, in place with root travel and heading |
| `turn_left_90`, `turn_right_90`, `turn_left_180`, `turn_right_180` | `--turns` | One-shot turns on the spot, with the rotation as root motion |
| `walk_path` or `run_path` | `--path POINTS` | One-shot walk along the points, with root motion, optionally over `--terrain` |

**Directions.**
- **Orientation:** the creature faces +Z, and **+X is its left**.
- **Speed:** backward and sideways movement is slower than forward, from an elliptical speed limit. Runs slow down more than walks, and upright bodies more than wide stances, so strides stay within the legs' reach.
- **The default `walk` and `run`** are unchanged.

**Turns.**
- **Speed:** the turn rate scales with the body. Long bodies, whose feet swing further, turn more slowly. Turning counts as movement when setting the stepping rate, so the feet keep pace.
- **Accuracy:** turns finish within a fraction of a degree of the target angle.
- **The report:** it gives each turn's final heading error and foot drift.

**Paths.**
- **The points:** recipe-space `x,z` points, with the creature starting at the origin facing +Z. Give them inline as `"0,1.5 1.5,3"`, or as a JSON file `[[0, 1.5], [1.5, 3]]`.
- **Steering:** the creature steers toward a point ahead of it on the path, slows down for sharp turns, and stops at the last point.
- **The report:** it gives the path length, the distance from the end, whether it finished, and foot drift.

### Leg pose checks

Planted feet aren't enough. A foot can stay put while its leg sprawls sideways, crosses under the body, or crosses its partner. Sideways travel and turning therefore take shorter, quicker steps, as animals do when they sidestep. Step length is also bounded by the creature's own stance: a foot's sideways half-stride may use at most 30% of its rest distance from the midline, so narrow stances sidestep and turn more slowly. A planted foot that is dragged toward the midline, as when a turn starts from standing, steps early.

Limbs swing fore and aft. A multi-jointed leg keeps each knee at its rest sideways offset, carried with the leg's hip-to-foot line, so a leg that leans or swings moves as one piece instead of kinking at the knee. Widely sprawling legs, such as an arthropod's, which reach more than 0.35 leg lengths sideways, keep their natural sweep around the hip. Upright bodies shift the pelvis only slightly over the supporting foot.

Every extra clip's report carries `leg_pose` figures, compared with the leg's rest stance:

| Figure | Limit | Meaning |
| --- | --- | --- |
| `max_splay_out_leg_lengths`, `max_splay_in_leg_lengths` | 0.25 | How far a foot moves outward or inward from its hip beyond its rest offset, in leg lengths |
| `min_midline_fraction_of_rest` | 0.5 | The foot's closest distance to the body midline, as a fraction of its rest distance; below 0 means it crossed under |
| `min_pair_gap_fraction_of_rest` | 0.5 | The closest gap between a left foot and its right partner, as a fraction of the rest gap; below 0 means they crossed |
| `max_sideways_sway_leg_lengths` | 0.12 in straight walks and runs | How far any knee, hock or foot wanders sideways relative to its hip over the clip. Sideways and turning clips move feet sideways by design, so the limit doesn't apply to them. |
| `max_knee_bow_leg_lengths`, `min_midline_clearance_leg_lengths`, `min_pair_gap_leg_lengths` | Report only | Knee bow out of the leg's line, and the raw midline and pair distances in leg lengths |

The build adds a `leg pose:` warning when a limit is crossed. The checks live in `globberator/leg_pose.py`.

The test suite also checks what the legs look like. `leg_pose.Outline` slices the skinned leg surface by height along each leg and requires every slice to stay within 0.03 leg lengths of its rest outline, measured across the leg's bend plane as it swings. This catches bulging knees and kinked or twisted segments even when every joint is in the right place.

## Uneven ground and reach targets

Both bake as extra clips alongside the regular ones, and both work in the `animate` preview.

```sh
python3 pf.py build RECIPE --review REVIEW.json --out DIR --terrain ground.obj [--terrain-clips walk,run] [--terrain-seconds 4]
python3 pf.py build RECIPE --review REVIEW.json --out DIR --reach-target X Y Z [--reach-limb UID]
python3 pf.py animate RECIPE --review REVIEW.json --clip walk --terrain ground.obj --out walk.mp4
python3 pf.py animate RECIPE --review REVIEW.json --clip reach --reach-target X Y Z --out reach.mp4
```

**Terrain.**
- **The mesh:** a ground mesh in `.blend`, `.obj`, `.ply`, `.stl`, `.glb` or `.gltf`, as authored in Blender. +Z is up, and the creature starts at the origin and walks straight ahead toward Blender −Y, which is recipe +Z. Files exported from Blender with default settings import correctly.
- **The motion:** each foot plants at the ground height under it. The body rises with its supports and tilts with the slope. Quadrupeds and wider stances follow the slope, while upright bodies stay nearly level.
- **The clip:** each clip in `--terrain-clips` bakes as `<clip>_terrain`. It's a one-shot clip **with root motion**, so the creature climbs and descends in any engine.
- **The report:** it gives the travel, planted-foot drift and sink, and swing lift for each clip.
- **Errors and warnings:** a build fails if there's no walkable ground under the start point, or if most samples miss the mesh. It warns when part of a walk runs off the edge.
- **In the export:** the terrain itself is never exported. The `animate` preview shows it.

**Reach target.**
- **The target:** a point in recipe space, with +Y up, +Z forward and the creature at the origin. Use `pf.py surface` or the review renders to find coordinates.
- **The arm:** the arm nearest the target reaches for it, or the arm named by `--reach-limb`. It follows the regular reach timing: extend, hold, return.
- **The clip:** it bakes as `reach_target`.
- **The report:** it gives the arm used, its length, the closest distance to the target, and whether the target is within reach. An out-of-reach target produces a warning, and the arm extends toward it as far as it can.

## Animation library

The [animation library](../animation_library/README.md) holds 348 original eight-frame pose sheets for 15 body plans: travel, transitions, idles, feeding, combat and reactions. Browse it offline in [index.html](../animation_library/index.html). List a recipe or a completed Globberator `.blend` to see the rig’s playable `native_clips` and the matching study entries. Pass the study’s `id` to `animations bake --entry`. For example, a legless crawl rig matching the serpentine deck can select `serpentine.bottom_slither`; its exported clip is named `crawl`. Repeat `--entry` to include additional ready studies in the same GLB.

For a hoofed quadruped with an accepted recipe review:

```sh
python3 pf.py animations list CREATURE.blend
python3 pf.py animations bake CREATURE.blend --review REVIEW.json --entry hoofed_quadruped.walk --out out/motion
```

- **Statuses:** `ready` entries have a native clip the rig supports. `reference_only` entries are pose guides for authoring new clips. `incompatible` and `unavailable` entries explain what is missing.
- **Bake report:** the bake writes a new GLB and a report with contact and deformation findings. If a finding needs review, the export is held until you rerun with `--accept-review`.
- **Open runtime gaps:** listed in the [checklist](../animation_library/CHECKLIST.md).

## Application coverage

`pf.py animations list` includes the rig's native clips even when no study deck matches its anatomy. An eight-legged rig can use its procedural gait directly. The hexapod tripod study still requires six legs.

| Application | Runtime behavior and limits |
| --- | --- |
| Braking and landing | `walk_halt` starts in stride and decelerates through the existing foot planner. `landing` starts at contact and absorbs the load on planted legs. |
| Hands and carrying | Suitable rigs can reach, grasp and bite across constructions. Rebuilding a basic hand adds independent thumb and finger influences for the fitted digit count. A hand fitted for knuckle support keeps its authored contact surface. |
| Climbing | `regrip` holds one wrist anchor while its partner opens, lifts and closes. It requires a pair of grasping arms. Wall traversal and reacquiring a wall after a fall require additional contact planning. |
| Feeding | An upright arm and articulated mouth enable `hand_feed`. Grounded rigs with jaws can `peck`. Water profiles with a moving mouth can `suction_feed`. |
| Flight | `takeoff` loads the legs before transitioning into flight. A four-legged rig with a multi-anchor gliding membrane and a flight profile can glide with its limbs spread. |
| Swimming | Paired paddles trim the bank during a turn. Surface fin and gill hinges also move relative to their mounts. |
| Axial and radial motion | Long, segmented legless crawl rigs can coil and release. A rebuilt radial bell can pulse about its fitted center or retract one rim sector while the opposite side holds still. |
| Sensing, display and reaction | A grounded rig can scan or startle while its feet hold position. The cervical rib hood supports a local display that returns to the fitted width. |

Run the application checks with `blender -b -t 4 --python-exit-code 1 -P tests/blender/application_motion.py`. They build fixtures from the shipped library, bake individual clips and sample the reimported GLB. Each result records the study's eligibility separately from the clip exercised.
