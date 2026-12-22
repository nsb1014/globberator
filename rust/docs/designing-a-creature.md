# Design a creature from a brief

Start with the features someone would recognise in silhouette. Use the
brief and any supplied views to decide how the animal carries its weight
or propels itself. For a text-only brief, make reasonable assumptions and
revise them when you see the blockout.

A four-legged burrower might need wide shoulders, short forearms and a low
head. Search for digging claws and examine the available mounts. A stock
limb chain can work if the joints reach the ground in the intended stance.
Changing the feet alone would leave the shoulder height and stride unresolved.
Start from `blank` and build the anatomy the brief calls for.

## The blank template

`new` writes `blank` by default, and `blank` is the only built-in starter
template (`--template blank`). Earlier versions also shipped a `quadruped`
starter; that starter was removed so new projects do not default to one body
plan. The blank has two
spine stations, `r0` at the rear and `r1` at the front, carrying the
bones `pelvis` and `chest`. These names are ordinary identifiers that you
can rename or replace. It has no limbs, parts or face.

The blank also sets `"motion": {"include": []}`, so it builds with no
animation clips. Add motion explicitly. Set `motion.include` to the clips
you want, or set `motion` as the example below does. Recipes without
`motion.include`, including those made from earlier blanks, keep the
engine's stock clip selection.

Stations in a version 1 recipe stay on the midline. To bend the trunk
sideways, roll its section or give each side its own extent, set
`"version": 2` or run `migrate`, as [trunk frames](trunk-frames.md)
describes. A version 2 recipe can also declare its own branched,
mirrored or station-bound joints with limits, as
[joint trees](skeleton.md) describes.

To replace the trunk with a native core, preview `swapCore` with
`rig resolve --ops OPS.json --revision SHA`, as
[topology edits](topology-edits.md) describes. The swap removes the
stations and the `pelvis` and `chest` bones.

## Worked example — a reed swimmer

The brief asks for a limbless swimmer with a broad, flat prow that slips
under reeds and a thin tail that sweeps sideways. Give the front most of
the width and leave several joints behind it for the travelling bend.
A continuous body can carry this design without separate feet or fins.

Run these commands from the checkout root with fresh output paths. For a
standalone installation, replace `python3 pf.py rust`
with `globberator`.

```sh
python3 pf.py rust new --template blank --name Reed --out reed.json
```

Save the following as `shape.json`. The spine runs from tail to nose.
The widest station sits just behind the nose, where its width is four
times its height. These proportions are design choices for this brief.

```json
[
  {"op":"set","path":"spine","value":[
    {"id":"s0","y":0.5,"z":-0.9,"w":0.025,"h":0.045},
    {"id":"s1","y":0.5,"z":-0.5,"w":0.045,"h":0.06},
    {"id":"s2","y":0.5,"z":-0.1,"w":0.09,"h":0.08},
    {"id":"s3","y":0.5,"z":0.25,"w":0.28,"h":0.07},
    {"id":"s4","y":0.5,"z":0.45,"w":0.18,"h":0.055}
  ]},
  {"op":"set","path":"rig.spine","value":[
    {"name":"tail_tip","station":"s0"},
    {"name":"tail","station":"s1"},
    {"name":"pelvis","station":"s2"},
    {"name":"chest","station":"s3"},
    {"name":"head","station":"s4"}
  ]},
  {"op":"set","path":"motion","value":{"locomotion":"axial_lateral","include":["swim"]}}
]
```

```sh
python3 pf.py rust apply reed.json shape.json --out swimmer.json
python3 pf.py rust render swimmer.json --views side,top --out views
```

Check the top view for the taper and the side view for clearance under
the reeds. If the front looks bulbous, reduce the height of the front
stations while preserving their width. Reapply the revised operations
to the original recipe and render again before continuing.

```sh
python3 pf.py rust motion plan swimmer.json --clips swim
python3 pf.py rust build swimmer.json --out game
```

Play the GLB from above. Check that the tail sweeps sideways and the wide
front stays steady enough to enter a gap. If the bend starts too far
forward, revisit joint placement and [motion controls](motion-controls.md).
For a full delivery, follow the [review workflow](../../AGENTS.md).
