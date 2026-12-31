---
name: globberator-shape
description: Create or edit rest geometry and materials for Globberator 3D creatures, characters or props, including imported GLB/OBJ geometry.
---

# Shape in Globberator

The installed `guide TOPIC#SECTION`, `find` and `describe` give exact controls. Choices can be mixed in one model.

- **Structure:** an axial spine provides transported mounts and axial support controls; a radial core provides sockets without a spine. Custom joint trees branch freely, with explicit placement and limits. `limbs` generate chains and optional tips; custom joint-attached parts allow other shapes and branching, but their joints and skin relationships are authored. See `creature-assembly`, `limb-shape`, `skeleton`.
- **Surface relationships:** `joined` (default) blends the root; `continuous` blends throughout, and either can fuse unintended skin at rest. `independent` gives each side its own shell and automatic weights; gaps and penetration can remain visible. `separate` adds an independently exported mesh and bone. Weld, overlap and clearance express measured connection intent, not a collision solver. See `rig-controls`.
- **Representation:** clay blends and bends but small features can disappear at sampling or LOD. Plates keep thin rigid shapes; rows repeat detail with additional pieces and optional bones. Anchored volumes add mass without moving pivots; membranes follow rails but are not cloth. Imported GLB/OBJ geometry can fuse (closed surface needed; fine features may disappear) or remain triangle-for-triangle (no weld); geometry import does not bring its rig, clips or materials. See `forms`, `clay-detail`, `rows`, `volumes-and-membranes`, `import`.
- **Edits and detail:** cages move both proportions and joints without adding triangles; sculpt alters the surface. Baked material detail changes shading, not silhouette; geometry changes silhouette but costs sampling and triangles. Clay previews omit baked color; exported GLB rendering shows it. See `cages`, `sculpting`, `material`.

The intended silhouette, proportions, joins and material should read from complementary views and in relevant poses. `designing-a-creature`, `presets` and `topology-edits` cover editable starting points and structural changes.
