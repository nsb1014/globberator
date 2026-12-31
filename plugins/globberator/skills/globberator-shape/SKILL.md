---
name: globberator-shape
description: Build or change the shape, parts, surface detail or color of a 3D creature, character or prop with Globberator.
---

# Shape in Globberator

The installed `guide TOPIC#SECTION`, `find` and `describe` give exact controls. Different methods can coexist in one model. Where parts meet, their `surface` setting, not the kind of joint, determines whether skin can be shared.

| What you want | Options | Tradeoffs |
| --- | --- | --- |
| Body structure | Axial spine, radial core, custom joint tree | Axial mounts and support controls follow a spine. Axial rigs can combine generated limbs and custom joints. A radial core has sockets without a spine. Spineless clips take direct bone/shape keys and a travel path, not holds, springs, drivers, glides or support schedules. Custom trees branch freely, with explicit placement and limits. See `motion-controls`. |
| A limb or appendage | Generated `limbs` or parts on authored joints | Generated chains provide sections and optional tips. Custom parts allow other shapes and branching; joint placement and skin relationships are explicit. Either can share skin with the body. |
| Continuous or crisp joins | `joined` (default), `continuous`, `independent`, `separate` | Joined blends at the root; continuous blends along the embedded length. Both can fuse unintended skin at rest. Independent shells retain crisp separate surfaces with no shared skin, so an edge may open or cut through during a bend. Separate adds its own exported mesh and bone. |
| Surface detail | Clay, rigid plates or repeated rows | Clay blends and bends; fine features can disappear at sampling or LOD. Plates retain thin rigid shapes. Rows repeat pieces and can add bones. |
| Sheets or anchored mass | Membranes or volumes | Membranes follow rails, not cloth dynamics. Volumes add mass without moving pivots. |
| Imported geometry | Fuse GLB/OBJ geometry or keep its triangles | Fusing needs a closed surface and can lose fine detail; kept meshes do not weld. Geometry import does not transfer rig, clips or materials. |
| Shape or proportion edits | Sculpt or cages | Sculpt alters surface shape. Cages move proportions and joints without adding triangles. |
| Fine appearance | Baked material detail or geometry | Material changes shading, not silhouette; geometry costs sampling and triangles. Clay previews omit baked color. |

Weld, overlap and clearance describe connection intent; they do not solve collisions. See `creature-assembly`, `limb-shape`, `skeleton`, `rig-controls` for structures and joins; `forms`, `clay-detail`, `rows`, `volumes-and-membranes`, `import` for representations; `cages`, `sculpting`, `material` for edits.

The intended silhouette, proportions, joins and material should read from complementary views and in relevant poses. `designing-a-creature`, `presets` and `topology-edits` cover editable starting points and structural changes.
