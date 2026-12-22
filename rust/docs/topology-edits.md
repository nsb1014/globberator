# Preview anatomy edits

Run `pf rust rig resolve RECIPE` to read the recipe revision, available
actions, resolved instances and fitted contacts. A revision binds the recipe
to the locked library and the Rust engine source. Use the same source recipe
and revision for both the preview and the final write.

```sh
pf rust rig resolve RECIPE --ops OPS.json --revision SHA
pf rust rig resolve RECIPE --ops OPS.json --revision SHA --out NEXT.json
```

`OPS.json` contains an array of edits. The resolver also accepts the
ordinary `apply` operations, such as `set` and `remove`, in the same
transaction. MCP exposes this workflow through the `rig` tool with action
`resolve`, the source recipe path, the `ops` file path and `revision`.

Use `swapTip` to seat a catalog tip on an existing limb or pair.
The built-in shortcut is `--limb fore --tip foot_hoof`.

```json
[
  {"op":"swapTip","uid":"fore","tip":"foot_hoof"}
]
```

Use `addPair` with a complete limb item to add both sides. This example
uses existing spine stations from a four-legged recipe (such as
`rust/examples/beagle/recipe.json`). Check the
target recipe's stations, existing mounts and side clearance first.

```json
[
  {"op":"addPair","item":{
    "uid":"middle","generator":"leg_digitigrade","role":"foreleg",
    "mount":{"bind":["r1","r2",0.85],"theta":-27,"depth":0.8}
  }}
]
```

Use `swapCore` to replace the body and reassign direct mounts by UID.
This example moves a mirrored appendage from a bell rim to an urchin
plate and changes the expected stock clip selection in the same edit.

```json
[
  {"op":"swapCore","body":{"part":"urchin_test"},
    "mounts":{"appendage":{"socket":"plate_1"}}},
  {"op":"set","path":"motion.include","value":["idle"]}
]
```

When moving to an axial core, include its `spine` stations and, if needed,
its `rigSpine` bone definitions in the edit. Supply compatible mounts
for items carried by the core. A core swap can also invalidate the scale
landmark, so use `set` to change `scale.measure` or `scale.metersPerUnit`
when the preview reports a scale diagnostic.

Inspect `applicable`, `diagnostics`, added, removed and changed bones,
available and lost actions, and `validatedClips`. The resolver reports
orphaned bindings with JSON Pointers into the candidate. Update an orphan
in the same edit and rerun from the source revision. The output file is
written only after the candidate resolves and its selected clips bake.

`anatomy.instances` gives each physical instance a UID and side. Its
feature keys map to exact exported bone names. Each instance also reports
its anatomical host and the bone that owns its transform. Use the
resolved contacts and fits to judge the new geometry, then run
`pf rust motion plan NEXT.json` for the support schedule and inspect
the exported actions.

Edits to authored joints (`insertJoint`, `branch`, `splitJoint`,
`reparent`, `detachJoint`, `mirrorJoint` and `removeJoint`) use the same
preview and revision. [Joint trees](skeleton.md#edit-the-tree) lists
their fields, `keep` and `remap`.
