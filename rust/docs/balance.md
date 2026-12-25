# See what holds it up

`motion balance` works out what a clip would take in the real world: what holds the creature up at each moment, whether it would tip or
slip, whether it falls as real weight does, and what each foot and joint carries. It changes nothing, and no clip has to pass. A cartoon
may float on purpose.

```sh
globberator motion balance RECIPE --clip walk --out DIR
globberator motion balance RECIPE --clip climb --held arm_L,arm_R@0.4-1.2 --out DIR
```

Use it when a pose looks as if it would fall over, a jump feels weightless, or a turn seems to need glue on its feet. It moves the weights
of [`rig mass`](mass.md) as the finished clip says, so set the creature's size and any `physics` first.

| Option | What it does |
| --- | --- |
| `--held` | What something outside the creature holds: a limb by its end, a bone, or a bar it hangs from. `NAME@0.4-1.2` holds from one second to another. A [hold](holds.md) on the `scene` counts already. A foot that a hold pins to the ground only stands there |
| `--friction` | 0 slides, 0.5 is about dry skin, 1 is rubber. 0.5 unless you say otherwise |
| `--over` | How many seconds each answer is a mean over. It starts at about 0.1 for a creature 1 m high and is less for a smaller one. Less shows sharper blows and more of the clip's own jitter |

## Read the answer

| Field | What it says |
| --- | --- |
| `heldUpBy` | The share of its weight that the `ground`, what is `held`, and `nothing` hold up, over the clip. A walk should have 0 for `nothing` |
| `missing` | The push and twist that the clip has and nothing in it gives, with the times. `way` is left, up and forward |
| `support` | The share of the clip's frames with something under it, and the share where a foot or grip comes or goes within `overS`. A frame stands for the time up to half a frame from it, so a touch or a grip of a few milliseconds counts as one frame |
| `air` | Each time with nothing under it, and by how much its middle strays then from moving as a thrown thing does, in m/s². 9.81 is hanging still. `riseTimes` is how many times as far it should rise, where that alone would put it right |
| `footing` | How far inside its feet the weight presses, counting how the body moves, at the worst time. Less than 0 is outside, where it would tip `toward` that side. Its feet are the ground they cover during `overS`, which is more than they cover at one moment where `feetChange` is `true`. `pastItsFeet` lists when it leans past them by more than 2% of its height |
| `gripNeeded` | The friction its feet need where they push hardest to the side. Above `friction` they slip |
| `carries` | Each foot or grip: its hardest push, when, and the share of the whole weight it carries on average |
| `joints` | The hardest each joint has to work, in newton metres. The 12 hardest, and all of them in `report.json`. Where something is `missing` it isn't known, and `jointsAt` says how much of the clip that leaves |
| `next` | What to change |

`balance.png` shows the worst moments from the side, the front and above. Black is the creature's middle with a line to the ground, green
is what stands, blue is each push, half as long as the creature is high for its whole weight, and red is where one push from the ground
would have to be. Red inside green is in balance. A red line from the middle is what is missing.

## Put it right

- **It tips in a pose or a slow clip.** Move the body over the feet that stand, before the other foot lifts. Key `bone:pelvis.translation`,
  and keep each foot where it is with a [hold](holds.md) on the `scene`. The [`balance` op](motion-ops.md) leans the spine away from a lifted leg.
- **It tips where it speeds up or stops.** Lean into it, as a runner does, or take longer over it.
- **A trot or a run leans past its feet a little.** Two feet at a time are a line, and a real animal catches itself with the next step.
  Look only if it is far or lasts long.
- **It floats.** `riseTimes` says how many times as far to lift the arc above the straight line from where it leaves to where it lands. A jump
  that is up for 0.4 s rises 20 cm whatever jumps. Without `riseTimes`, height isn't what is wrong: look at the time in `air`.
- **A swimmer or a flyer** has `nothing` at 1, which is right. `missing.way` then says how much the water or the air has to give.

## What it leaves out

- **Blows.** A push is a mean over `overS` seconds. A hard landing is harder for a moment, and a foot that is down for a part of that time
  counts for all of it.
- **How feet share.** Four feet can share a weight in many ways. This is the one with the least push in all, so read a foot's number as
  fair and not as the only one.
- **Ground that isn't level,** and things it stands on. Name what it stands on with `--held` if it has a bone of its own.
- **Skin that slides or changes size.** Every bone carries its own flesh as one solid piece.
- **Skin near the ground.** Within 1% of the creature's height it counts as standing.
- **Truth about strength.** It doesn't know how strong a muscle is.
