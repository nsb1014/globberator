# Inspect part evidence and preview a rig edit

Use `globberator catalog audit --seed 55` to evaluate the active locked
library. Redirect its JSON to a review artifact. Each row records the card
and geometry digest, actual sampled parameters (including four combined
samples), and separate results for geometry and reference tip placement.
A successful placement means the paired chain layout succeeded. Check the
deformed mesh before relying on skin, clearance or action support. Untested
stages remain explicit. Audit data never changes a build.

Use `globberator search hoof --socket foot` to filter declarations and
`globberator describe --part foot_hoof` to inspect the contact card.
A declaration alone cannot prove that a particular pairing works.

Run `globberator rig resolve quadruped.json` and copy its revision into
the following preview. Change the limb UID to match the input.

```sh
globberator rig resolve quadruped.json --limb fore --tip foot_hoof --revision "$REV"
```

Add `--out next.json` to save the validated candidate to a fresh path.
The operation replaces the entire tip declaration for the selected UID.
It preserves paired construction, measures catalog feet using tipMesh,
keeps the procedural paw override, and records the removed bones. It rebuilds
the rig and clips before writing. A changed recipe or library lock requires
a fresh preview. Inspect the returned fits, contacts and action list before
accepting the candidate. The MCP equivalents are catalog/audit and rig/resolve.

## Native leg recipe

On an existing mounted limb, set `"generator":"leg_digitigrade"` and
`"params":{"hock_lift":0.6,"size":1}`. Omit segments and radii. Keep
the UID, mount, foreleg or hindleg role and an optional matching set of
joint names. The hock control covers 0 through 1. Omit the tip for the
procedural digitigrade paw, use `"tip":{"part":"foot_hoof"}` for the
catalog hoof, or set the tip to null to leave the chain bare.
A family hint on an existing chain leaves construction unchanged.
