# Design a creature from a brief

## The blank template

`new` writes a trunk with rear `r0`, front `r1`, bones `pelvis` and `chest`; no limbs, parts or clips. Rename or replace them. For clip selection see [motion controls](motion-controls.md#select-authored-clips).

[Trunk frames](trunk-frames.md) define curves, roll, asymmetric sections and [upright mounts](trunk-frames.md#an-upright-body). [Joint trees](skeleton.md) support branched, mirrored and station-bound joints with limits.

Preview a trunkless `swapCore` with `rig resolve --ops OPS.json --revision SHA`; it removes spine stations, `pelvis` and `chest`. See [topology edits](topology-edits.md).

## Worked example — a reed swimmer

This limbless swimmer uses a broad, flat prow and tapering tail with joints for a travelling bend.

```sh
globberator new --template blank --name Reed --out reed.json
```

Save as `shape.json`: nose-to-tail stations/bones, broadest section width 4× height behind the nose.

```json
[
  {"op":"set","path":"spine","value":[
    {"id":"s4","y":0.5,"z":0.45,"w":0.18,"h":0.055},
    {"id":"s3","y":0.5,"z":0.25,"w":0.28,"h":0.07},
    {"id":"s2","y":0.5,"z":-0.1,"w":0.09,"h":0.08},
    {"id":"s1","y":0.5,"z":-0.5,"w":0.045,"h":0.06},
    {"id":"s0","y":0.5,"z":-0.9,"w":0.025,"h":0.045}
  ]},
  {"op":"set","path":"rig.spine","value":[
    {"name":"head","station":"s4"},
    {"name":"chest","station":"s3"},
    {"name":"pelvis","station":"s2"},
    {"name":"tail","station":"s1"},
    {"name":"tail_tip","station":"s0"}
  ]},
  {"op":"set","path":"rig.constraints","value":{
    "pelvis":{"type":"hinge","axis":[0,1,0],"min":-15,"max":15},
    "tail":{"type":"hinge","axis":[0,1,0],"min":-25,"max":25},
    "tail_tip":{"type":"hinge","axis":[0,1,0],"min":-25,"max":25}
  }},
  {"op":"set","path":"motion","value":{"clips":{"swim":{
    "ground":false,"length":1.2,"loop":true,"tracks":{
      "bone:pelvis.rotation":[[0,0,0,0],[0.3,0,8,0],[0.6,0,0,0],[0.9,0,-8,0],[1.2,0,0,0]],
      "bone:tail.rotation":[[0,0,-12,0],[0.3,0,0,0],[0.6,0,12,0],[0.9,0,0,0],[1.2,0,-12,0]],
      "bone:tail_tip.rotation":[[0,0,0,0],[0.3,0,-18,0],[0.6,0,0,0],[0.9,0,18,0],[1.2,0,0,0]]
    }
  }}}}
]
```

```sh
globberator apply reed.json shape.json --out swimmer.json
globberator render swimmer.json --views side,top --out views
```

A bulbous prow can be flattened by reducing front station height, retaining width.

```sh
globberator motion plan swimmer.json --clips swim
globberator build swimmer.json --out game
```

Tail motion is lateral; the prow stays steady. Adjust joints/tracks if the bend starts too far forward.

### Remove a field without removing its part

`apply` can delete a field with `{"op":"remove","uid":"skull","path":"mount.frame"}`
or a root path such as `{"op":"remove","path":"/parts/0/mount/frame"}`.
Use only `uid` (no path) to remove an entire part, limb or spine station.
A path must already exist; an array element is removed, not replaced with null.
For `set`, supply `value` explicitly, including null if that is what you mean.

A part mounted `on` another part now honors its top-level `offset` in
the host mount frame, even without an explicit orientation. Recipes that
previously contained an ignored offset may move on rebuild; remove that
offset if the original placement was intentional. Existing `params.offset`
still works independently.
