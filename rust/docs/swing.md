# Swing with real weight

`motion swing` lets a tail, a neck, an ear, a trunk or a limp limb swing in a clip as solid pieces of their real weight. It solves the
physics once and writes the result into the recipe as an ordinary change you can edit. The rest of the creature keeps to its clip.

```sh
globberator motion swing RECIPE --clip walk --part tail --out DIR
globberator motion swing RECIPE --clip carried --part fore_L --limp --out DIR
```

`--part` takes a limb, a part with a `chain`, or a bone. A name without `_L` or `_R` means both sides. What hangs on a named bone goes
along with it as one solid piece. If the clip moves something that hangs there, such as a jaw on a head, name that too.

## Use it, or a spring?

A `dynamics` spring is set once, works in every clip and costs nothing extra to edit, so start there. Use `motion swing` when weight
should show: a heavy tail in a hard stop, a head that nods with each step, a limb that nothing holds. If the part has a spring already,
the result takes its place in this clip. You don't have to turn it off.

## Set how it moves

| Option | What it does |
| --- | --- |
| `--freq` | How firmly it is held in the clip's pose: how many times it would swing in a second. Higher follows the clip more closely. 2 unless you say otherwise, which is a place to start and not a fact about any animal |
| `--damping` | How soon it settles. 0.1 swings on, 1 stops without passing its pose. 0.3 unless you say otherwise |
| `--limp` | Nothing holds it up, so it hangs as a rope does. It is kept from spinning about its own length, which keeps the answer steady and isn't measured from any tissue |
| `--most` | The most any joint turns away from the clip, in degrees. 60, or no limit with `--limp` |

A bigger body swings slower. A limp part that is 1 m long swings about 0.6 times in a second, one of 25 cm 1.2 times, and one of 4 m
0.3 times. For a part with some muscle in it, try two to four times that. The clip's pace matters too: near the pace of the steps a part swings
widest, well below it the part lags, and well above it the part follows. Set the creature's size first, with `scale.metersPerUnit`.

A pose in the clip counts as held: the spring already carries the weight there. The part sags or swings when the body tips, speeds up,
stops or turns.

A joint keeps the limits that the recipe gives it, a cone as a cone, and a knee or an elbow bends only the way it does. Without limits of
its own, a tail or a neck bends every way. A clip that is past a limit already may stay there but goes no further.

## What throws it

What carries the part is taken from the finished clip: the path it travels, springs on the bones above, and roots that glide. So you can
name only the end of a tail, and it rides on what the rest of the tail does.

| Clip | What the part feels |
| --- | --- |
| In place, or a loop that goes straight on | The body's own movement. Going straight on at one speed throws nothing |
| A loop that turns, or drifts to a side | Its path as well, so a tail swings out from the turn |
| A clip that plays once | Its path, with each start and stop |

A loop runs round until it repeats by itself. One that never settles is refused, with how far off it is. Raise `--damping`, or move `--freq`
away from the pace of the loop. A `--most` much smaller than the swing does this too, as the part strikes it and glances off another way
each round. Raise `--freq` for a smaller swing, and keep `--most` for the odd jerk.

## Read the answer

| Field | What it says |
| --- | --- |
| `pieces` | What each weighs, the most it turns away from the clip and when. `atLimit` is the share of the clip it spends at a limit. `takenAsFixed` names bones that move on it but were weighed as if they didn't |
| `pull` | The hardest it pulls on the body, in newtons, and how many times its own weight that is |
| `body` | Where the clip takes the body, and how closely that was followed |
| `roundsToRepeat` | How many rounds the loop took to repeat |
| `insteadOf` | The springs it takes the place of |
| `saved` | The saved recipe, posed again at every frame and halfway between: how far it is from what was worked out, and past a limit. `solverPutBackDeg` is the most the solver went past a limit before it was put back. If that is more than a degree or two, raise `--damping` or `--freq` |
| `contact` | A quick look for parts that go into the body or the ground. See below |
| `next` | What to do about any of this |

## Try it and change it

Look at the candidate with `globberator try DIR/recipe.json --against RECIPE --clip walk`. The change is a row of `motion.corrections`, with a few keys for
each bone. Delete the row to undo it.

Run it again after you change the clip, the shape or the weights. A second run on the same clip and parts replaces its own row. `--id` gives
the row another name.

## What it leaves out

- **Contact.** A swinging part passes through the body and the ground. `contact` only looks at the full mesh at each frame, and at the
  ground only while the clip says it is on it. Measure the candidate with [`motion touch`](touch.md) and `motion audit`. Clear what is left with
  `motion clear`, and give that an `--id` of its own.
- **Skin that can't be weighed.** An open sheet, or a skin that crosses itself, holds no sure weight, so a part with one is refused. Close
  it, or give the part a `mass` in `physics.parts`.
- **Joints that slide.** A bone that slides on another swinging bone, or changes size, is refused.
- **Feet that stand.** A swinging leg doesn't keep its foot planted, so use this on limbs that hang or are carried.
- **Balance.** The body does what the clip says, however hard that would be. A heavy tail doesn't push it over.
- **Water and air.** A fin or a feather swings as if in still air without drag.
- **Truth about muscle.** Weights are estimates (see `rig mass`), and `--freq` is your choice, not a measurement.
