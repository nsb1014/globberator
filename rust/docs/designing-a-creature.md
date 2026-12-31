# Design a creature from a brief

## The blank template

`new` creates rear r0 and front r1, pelvis and chest, with no limbs, parts or clips. Rename or replace them freely. [Trunk frames](trunk-frames.md), [upright mounts](trunk-frames.md#an-upright-body), [joint trees](skeleton.md), [clip selection](motion-controls.md#select-authored-clips). Trunkless `swapCore` removes stations/pelvis/chest ([topology edits](topology-edits.md)).

## Worked example — a reed swimmer

The broad, flat prow leads a tail that bends laterally through nose-to-tail joints. Save the edits as shape.json:

```sh
globberator new --template blank --name Reed --out reed.json
```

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

```sh
globberator motion plan swimmer.json --clips swim
globberator build swimmer.json --out game
```

If the prow is bulbous, lower the front station height without changing width. If the tail bends too far forward, revise joints or tracks.

### Remove a field without removing its part

For `apply`, use `{"op":"remove","uid":"skull","path":"mount.frame"}` or the root path `/parts/0/mount/frame`. A UID alone deletes the item or station. The path must exist. Removing from an array deletes the element rather than replacing it with null. Set requires a value, including explicit null. A part mounted `on` honors its top-level offset in the host frame even without orientation. Remove a previously ignored offset if its effect is unintended. params.offset is independent.
