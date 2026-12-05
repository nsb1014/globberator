# Editor

Human-only: the Blender GUI. Agents use the `pf` CLI instead.

Install the add-on and open Blender with `blender --app-template Globberator` (see the [README](../README.md#install)). The editor is in the 3D viewport sidebar, under the **Globberator** tab. Every edit goes through the recipe, so Blender's undo covers it.

## Panels

1. **Creature.** Start a new creature, or open or save a recipe. **Preview** rebuilds quickly. **Sculpt** fuses the skin into one remeshed surface, which is what exports use. Spine edits keep the floor fixed so the legs don't jump. Leg edits re-find the floor automatically, and **Reground** re-finds it on demand. **Rebuild on edit** rebuilds after each change.
2. **Parts.** The palette lists every active family, grouped into locomotion, manipulation, feeding, sensory and aesthetics. Pick a shape and click a host surface.
   - Research limbs place an articulated joint chain with its sculpt.
   - Limb tips attach at the end of the host limb. Sucker rows attach to a limb surface.
   - Select the radial bell to change the body plan.
   - Paired families place reflected twins. Families with flexible symmetry place one centered instance when dropped within 12 degrees of the midline.
   - Drop a nose pad on the tip of a muzzle to seat it in the muzzle's frame.
3. **Selection.** **Isolate shape** shows one part or limb so you can edit its controls. Limbs have editable joint offsets and radii. Switch back to the creature to change an instance's scale, rotation or placement. **Move to surface** picks a new location for the selected instance and its twin. For a hoof, **Groove width** (`split`) sets the gap: zero closes it into a rounded boot, and 0.6 is the cloven default.
4. **Spine.** Edit the body rings. A body attachment records two ring IDs and its fractional position between them, so edits elsewhere on the spine keep it in place, and widening its own strip carries the part outward.
5. **Animate & export.** Bake the available clips, play them, and export GLB, FBX, USDZ or OBJ. **Render assembly review views** renders front, side, three-quarter and head views. Inspect them against your reference, then accept the assembly. Exports and baking require an accepted review, and any recipe edit clears it.

## Review checklist

Check the eye against the jaw and horn roots, the wing roots against the shoulders, foot placement, and tail attachment, wherever they apply. A part can pass contact checks and still sit in the wrong anatomical region.
