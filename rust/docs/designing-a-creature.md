# Design a creature from a brief

## The blank template

`new`: rear r0/front r1, pelvis/chest, no limbs/parts/clips; rename/replace freely. [Trunk frames](trunk-frames.md), [upright mounts](trunk-frames.md#an-upright-body), [joint trees](skeleton.md), [clip selection](motion-controls.md#select-authored-clips). Trunkless `swapCore` removes stations/pelvis/chest ([topology edits](topology-edits.md)).

## Worked example — a reed swimmer

Broad flat prow, tail bends laterally via nose-to-tail joints. Save edits as shape.json:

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

Bulbous prow: lower front station height, retain width. Tail bends too far forward: revise joints/tracks.

### Remove a field without removing its part

`apply`: `{"op":"remove","uid":"skull","path":"mount.frame"}` or root path `/parts/0/mount/frame`; uid alone deletes item/station. Path must exist; arrays remove element, not null. Set requires value incl explicit null. Mounted `on` honors top-level offset in host frame even without orientation; previously ignored offset may change shape, remove if unintended. params.offset independent.
