# Build and inspect a creature with the Blender builder

These guides use the optional [Blender builder](../docs/blender-builder.md).
The default Rust engine builds the same three creatures from
[`rust/examples`](../rust/examples).

To reproduce a completed showcase, choose an example and run its Bash commands from the repository root. Each starts with a fitted JSON recipe, locally authored parts and motion, and its own temporary copy of the framework. The output is an editable Blender rig and a GLB you can reopen in an empty scene. The model API is optional and these commands run offline.

| Example | What the agent builds | Expected GLB clips |
| --- | --- | --- |
| [Standing Beagle](land/README.md) | A measured quadruped with a fused elbow and flexing drop ears | `idle`, `walk`, `run`, `sniff` |
| [Samara moth](flight/README.md) | Paired sails and delayed bend and roll at the spoon-shaped tips | `wingbeat` |
| [Vesper ray](swim/README.md) | A traveling bend across each pectoral fin | `pelagic_cruise` |

Use Git, Bash, Python 3.12 and Blender **4.3.2** with NumPy and SciPy in Blender's Python. Keep the same shell between code blocks. A full clone contains the runtime pin `5e8d8df0c10c04b9d4f05fe074ad286146258b33`. Verify with `git cat-file -e '5e8d8df0c10c04b9d4f05fe074ad286146258b33^{commit}'`. For a shallow clone, fetch the missing history first. Source ZIPs lack the Git object used by the preparers. Other Blender versions may change the remesh, action API or exported bytes.

Inspect the generated review images before recording your acceptance note. After export, open the GLB in a fresh scene, play the named clips, and compare the silhouettes and moving joins against the credited references. The audit samples the exported rig for movement, binding and deformation. It cannot establish breed fidelity, biological timing or how a loop feels at normal speed. Each guide identifies the inputs and limitations specific to its asset.
