# Animation

Every creature animates procedurally from its rig, and the motion is baked into standard animation clips. Exported GLB files carry a skinned mesh and its clips, so they import directly into game engines and tools that read glTF. You can also select clips from the animation library for a finished creature.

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

The [animation library](../animation_library/README.md) holds 348 original eight-frame pose sheets for 15 body plans: travel, transitions, idles, feeding, combat and reactions. Browse it offline in [index.html](../animation_library/index.html). Match a completed creature to the library's entries, then bake the selected native clips:

```sh
python3 pf.py animations list CREATURE.blend
python3 pf.py animations bake CREATURE.blend --review REVIEW.json --entry hoofed_quadruped.walk --out out/motion
```

- **Statuses:** `ready` entries have a native clip the rig supports. `reference_only` entries are pose guides for authoring new clips. `incompatible` and `unavailable` entries explain what is missing.
- **Bake report:** the bake writes a new GLB and a report with contact and deformation findings. If a finding needs review, the export is held until you rerun with `--accept-review`.
- **Open runtime gaps:** listed in the [checklist](../animation_library/CHECKLIST.md).
