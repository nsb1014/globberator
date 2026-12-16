# Native library tip rigging

A tip has its own bone below the chain terminal. The catalog's hinged tip
families, `hand_pincer` and `pincer_crescent`, now use that tip's rest frame
(including rotation and reflection) for the exported jaw rotation. A working
grip hinge enables `grasp`; `regrip` is available to a pair of grasping arms.
`regrip` is not included in default exports. A rigid hand does not get either
action merely for being a hand.

### Foot support

On a **library foot tip mounted on a leg**, choose how to get rest heel, sole,
and toe points:

- Omit `tip.contactMode` to retain the existing chain-terminal sampling
  (including the native `paw_digitigrade` and authored primitive paths).
  Catalog tips own separate skin weights, so this legacy mode can sample the
  end of the leg rather than its foot, or find no heel/toe points at all.
- `"contactMode": "tipMesh"` measures the exposed rest clay vertices with
  majority skin weight in the tip's subtree, not the leg terminal. It uses
  the low 15% of that mesh's vertical span for front/rear support extrema;
  these are mesh support samples, not labeled anatomical landmarks. If fewer
  than three vertices qualify, the build fails with a useful diagnostic
  rather than reporting guessed points. Expose the tip, refine the voxel,
  or remove this mode if terminal sampling is what you need.
- `"contactMode": "anatomical"` uses the heel, sole, and toe from a catalog
  motion card. It applies the same rot, size/seat, socket frame, mirror and
  fit as the clay. It preserves published landmarks instead of overwriting
  them with mesh samples. These are default-family landmarks: controls that
  change shape or topology may move the actual underside relative to them.
  Use `tipMesh` when the built surface, not the default anatomy, is the
  intended support. This option needs all three markers on the card.

Example: `"tip": {"part":"foot_hoof", "contactMode":"tipMesh"}`.

Both explicit modes export heel/toe markers and the exact selected sole
socket in the terminal frame; the animator uses the selected heel/sole/toe.
Neither mode is a proof that the entire deformed mesh clears the ground.
Review the posed foot, especially after major changes to fit or rotation.
Explicit modes reject hand sockets, non-leg roles, and non-catalog tips.
The procedural `paw_digitigrade` override retains its existing controls and
geometry; it does not instantiate its catalog card or use these modes.

### Native constructors

All 15 limb generators and four non-axial body parts are registered.
See [assembly, paired edits and evidence](creature-assembly.md).
An authored `chain` with a family hint retains its original geometry.
