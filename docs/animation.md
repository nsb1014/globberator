# Animation

Read when choosing which clips a creature gets, baking extra locomotion clips, or selecting library studies. For an action no native clip or `ready` study covers, use [custom motion](custom-motion.md). Flag details: `pf build --help`, `pf animate --help`.

Every rig animates procedurally from its parts' `motion` data. `pf build` bakes each clip to its own NLA track and exports them all. Walk clips are baked in place, and the report records root travel.

## Native clips

| Rig or `locomotion` profile | Clips |
| --- | --- |
| Solid or skin rigs | `idle`, `walk`, `run`, `roar`. `wave` needs an arm; `hop` needs support limbs. Legless rigs slither. |
| Metaball rigs | `idle`. Support limbs add `walk`, `run` and `hop`; arms add `wave`; a moving mouth adds `roar`. |
| Arms, articulated graspers, articulated mouths | `reach`, `grasp` and `bite` respectively, in any construction mode |
| `crawl` | `crawl` |
| `axial_vertical`, `axial_lateral`, `paddling` with paddles | `swim` (metaball also gets `swim_turn`) |
| `flight` with wings or flapping parts | `fly`, `glide` (metaball also gets the fly and glide transitions). Air clips bake with the lowest point 2% of wing span above ground. |

`pf animations list RIG` prints the rig's `native_clips`, which is the authoritative list. Compare it with the expected clip list before building.

How the animator behaves, for diagnosing results:

- **Joints:** stay within `bend_deg` or the recipe's `bend_limits`. Stride and body height are planned from the reach those limits allow.
- **Rest states:** limbs take their part's pose for each state. Wings stay `stowed` on the ground and in water, and spread only for flap actions (`roar`, `hop`) and in the air.
- **Feet:** roll according to `stance` and `contacts`. Legs use IK. Crowded point-footed limbs spread their footprints so neighbors clear.
- **Arms:** swing opposite the nearest support limb on the same side.
- **Chains:** one segment is rigid, two segments bend at one joint, longer chains follow their authored bend directions.
- **Hinges:** move by their role (see [recipes](recipes.md#conventions)).

## Extra locomotion clips

```sh
pf build RECIPE --review REVIEW_DIR/review.json --out DIR --directions 8 --turns
pf build RECIPE --review REVIEW_DIR/review.json --out DIR --path "0,1.5 1.5,3 3,3" [--path-clip run] [--terrain ground.obj]
pf build RECIPE --review REVIEW_DIR/review.json --out DIR --terrain ground.obj [--terrain-clips walk,run]
pf build RECIPE --review REVIEW_DIR/review.json --out DIR --reach-target X Y Z [--reach-limb UID]
pf animate RECIPE --review REVIEW_DIR/review.json --clip CLIP --out CLIP.mp4   # preview any clip; accepts the same motion flags
```

| Clips | Flag | Kind |
| --- | --- | --- |
| `walk_back`, `walk_left`, `walk_right`, same for `run` | `--directions 4` | In-place loops with root travel, facing forward |
| The above plus `walk_fwd_left`, `walk_fwd_right`, `walk_back_left`, `walk_back_right`, same for `run` | `--directions 8` | As above |
| `walk_turn_left`, `walk_turn_right`, `run_turn_left`, `run_turn_right` | `--turns` | Curving in-place loops with root travel and heading |
| `turn_left_90`, `turn_right_90`, `turn_left_180`, `turn_right_180` | `--turns` | One-shot turns on the spot, rotation as root motion |
| `walk_path` or `run_path` | `--path POINTS` | One-shot along recipe-space `x,z` points, with root motion. Steers ahead, slows for sharp turns, stops at the last point. |
| `CLIP_terrain` | `--terrain MESH` | One-shot over the ground mesh, with root motion. The mesh is never exported. |
| `reach_target` | `--reach-target X Y Z` | Extend, hold, return toward a recipe-space point |

- **Directions:** the creature faces +Z and +X is its left. Backward and sideways speeds are lower than forward.
- **Terrain:** Blender Z up, start at the origin walking toward Blender −Y. The build fails if there is no ground under the start or most samples miss the mesh, and warns if the walk runs off an edge.
- **Reports:** turns give heading error and foot drift; paths give length, distance from the end and whether the walk finished; terrain gives drift, sink and swing lift; reach gives the arm used and the closest distance. An out-of-reach target produces a warning.

### Leg pose limits

Each extra clip's report includes `leg_pose` figures. The build adds a `leg pose:` warning when a limit is crossed (`globberator/leg_pose.py`).

| Figure | Limit |
| --- | --- |
| `max_splay_out_leg_lengths`, `max_splay_in_leg_lengths` | 0.25 |
| `min_midline_fraction_of_rest` (below 0 means the foot crossed under the body) | 0.5 |
| `min_pair_gap_fraction_of_rest` (below 0 means the feet crossed) | 0.5 |
| `max_sideways_sway_leg_lengths` (straight walks and runs only) | 0.12 |
| `max_knee_bow_leg_lengths`, `min_midline_clearance_leg_lengths`, `min_pair_gap_leg_lengths` | Report only |

## Animation library

The [library](../animation_library/README.md) holds eight-frame pose sheets for many body plans: travel, transitions, idles, feeding, combat and reactions. [`manifest.json`](../animation_library/manifest.json) is the machine-readable index.

```sh
pf animations list CREATURE.blend
pf animations bake CREATURE.blend --review REVIEW_DIR/review.json --entry hoofed_quadruped.walk --out DIR
```

| Status | Meaning |
| --- | --- |
| `ready` | The rig has a native clip that plays this study. Pass its ID to `--entry`; repeat `--entry` for more. |
| `reference_only` | A pose guide for [custom motion](custom-motion.md) |
| `incompatible`, `unavailable` | The listing says what is missing |

The exported clip takes its native name: for example, `serpentine.bottom_slither` exports as `crawl`. If the bake flags contact or deformation, the export is held. Inspect the finding, then rerun with `--accept-review`. Open runtime gaps are tracked in the [checklist](../animation_library/CHECKLIST.md).

## Application clips

| Application | Behavior and requirements |
| --- | --- |
| Braking and landing | `walk_halt` decelerates from stride. `landing` absorbs load on planted legs. |
| Hands and carrying | `reach`, `grasp`, `bite` on suitable rigs. Rebuilt basic hands get thumb and finger influences. |
| Climbing | `regrip` needs a pair of grasping arms. No wall traversal. |
| Feeding | `hand_feed` (upright arm + articulated mouth), `peck` (grounded with jaws), `suction_feed` (water profile with a moving mouth) |
| Flight | `takeoff` loads the legs first. Four-legged rigs with a multi-anchor gliding membrane can glide with limbs spread. |
| Swimming | Paired paddles trim bank during turns. Fin and gill hinges move. |
| Axial and radial | Long segmented crawlers coil and release. A radial bell pulses or retracts one rim sector. |
| Sensing and reaction | Grounded rigs `scan` or `startle` with feet planted. A cervical rib hood can display. |

Regression: `blender -b -t 4 --python-exit-code 1 -P tests/blender/application_motion.py`.
