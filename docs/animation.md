# Animation

Every creature animates procedurally from its rig. There are three ways to use the motion:
- baked Blender actions in the export
- clips selected from the animation library
- runtime bindings for Godot

## Procedural motion

`globberator/animator.py` plans footprints for 0 to 8 or more legs:
- **Legs:** FABRIK IK, with standing clearance chosen from leg reach and stride. The torso is posed first, then the limbs.
- **Body:** spine, neck and tail motion, plus part behaviors: eyes look and blink, jaws open, ears flop, wings flap. The legless gait keeps spine undulation.
- **Arms:** arm swing follows the nearest leg on the same side.
- **Chains:** one segment is a rigid span, two segments use a single bend, and longer chains follow their authored bend directions.

Which clips a creature gets depends on its rig and its recipe's `locomotion` profile:

| Rig or profile | Clips |
| --- | --- |
| Any creature | `idle`, `walk`, `run`, `roar`, `wave`, `hop` (with metaball construction, only the ones the anatomy supports) |
| Metaball arms, graspers, jaws | `reach`, `grasp`, `bite` |
| `crawl` | `crawl` |
| `axial_vertical`, `axial_lateral`, and `paddling` with paddles | `swim` (with metaball construction, also `swim_turn`) |
| `flight` with wings or flapping parts | `fly`, `glide` (with metaball construction, also the fly and glide transitions) |

`globberator/baker.py` bakes each clip to an action on its own NLA track, so every exporter carries all clips. Walk clips are baked in place, and the build report records root travel.

```sh
python3 pf.py animate RECIPE --review REVIEW.json --clip walk --out walk.mp4    # also --view, --seconds, --inplace
python3 pf.py turntable RECIPE --review REVIEW.json --out turntable.mp4
```

### Verify an exported walk

```sh
python3 pf.py build RECIPE --review REVIEW.json --out out/asset/export --formats glb --contacts
python3 tests/blender/export_contact.py -- out/asset/export/CREATURE.glb
```

`--contacts` adds stance timing to the build report. The check finds rigidly weighted sole vertices in the reimported mesh, measures their height and world-space drift during stance, and requires each foot to lift.

## Animation library

The [animation library](../animation_library/README.md) holds 348 original eight-frame pose sheets for 15 body plans: travel, transitions, idles, feeding, combat and reactions. Browse it offline in [index.html](../animation_library/index.html). Match a completed creature to the library's entries, then bake the selected native clips:

```sh
python3 pf.py animations list CREATURE.blend
python3 pf.py animations bake CREATURE.blend --review REVIEW.json --entry hoofed_quadruped.walk --out out/motion
```

- **Statuses:** `ready` entries have a native clip the rig supports. `reference_only` entries are pose guides for authoring new clips. `incompatible` and `unavailable` entries explain what is missing.
- **Bake report:** the bake writes a new GLB and a report with contact and deformation findings. If a finding needs review, the export is held until you rerun with `--accept-review`.
- **Open runtime gaps:** listed in the [checklist](../animation_library/CHECKLIST.md).

## Runtime motion in Godot

```sh
python3 pf.py build RECIPE --review REVIEW.json --runtime-motion --formats glb --out DIR
```

This writes a rigged GLB with no baked clips, plus a motion JSON file. The JSON's `poses` section describes ground-relative steps, lift and stride scaled by leg length, a limb-relative reach pose, and spring settings. Its `limbs` and `parts` sections bind named joints to roles.

Add [creature_motion.gd](../godot/creature_motion.gd) below the imported `Skeleton3D` and call `configure()` with the parsed motion JSON:
- **Travel:** call `drive("walk", forward_speed)` or `drive("run", forward_speed)` with the speed of the actor that owns movement. The modifier groups legs by length, holds stance targets in world space and solves the chains.
- **Uneven ground:** set `ground_at` to a callable that returns the ground height at a world position.
- **Reaching and hinged parts:** call `reach(limb_id, world_target)` for a grasper, or `set_part_amount(part_id, amount)` for a hinged part. Uncontrolled chains get spring motion.
- **Rebuilt assets:** call `configure()` again if you replace the imported asset with a rebuilt version.

The integration checks are in [tests/README.md](../tests/README.md#godot-runtime).
