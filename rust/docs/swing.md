# Swing with real weight

`motion swing` lets a tail, a neck, an ear, a trunk or a limp limb swing in a clip as solid pieces of their real weight. It solves the
physics once and writes the result into the recipe as an ordinary change you can edit. The rest of the creature keeps to its clip.

```sh
globberator motion swing RECIPE --clip walk --part tail --out DIR
globberator motion swing RECIPE --clip carried --part fore_L --limp --out DIR
```

`--part` takes a limb, a part with a `chain`, or a bone. A name without `_L` or `_R` means both sides. What hangs on a named bone goes
along with it.

## Use it, or a spring?

A `dynamics` spring is set once, works in every clip and costs nothing extra to edit, so start there. Use `motion swing` when weight
should show: a heavy tail in a hard stop, a head that nods with each step, a limb that nothing holds. If the part has a spring already,
the result takes its place in this clip. You don't have to turn it off.

## Set how it moves

| Option | What it does |
| --- | --- |
| `--freq` | How firmly it is held in the clip's pose: how many times it would swing in a second. 2 unless you say otherwise. Higher follows the clip more closely |
| `--damping` | How soon it settles. 0.1 swings on, 1 stops without passing its pose. 0.3 unless you say otherwise |
| `--limp` | Nothing holds it up, so it hangs as a rope does |
| `--most` | The most any joint turns away from the clip, in degrees. 60, or no limit with `--limp` |

A bigger body swings slower. A limp part that is 1 m long swings about 0.6 times in a second, one of 25 cm 1.2 times, and one of 4 m
0.3 times. For a part with some muscle in it, try two to four times that. Set the creature's size first, with `scale.metersPerUnit`.

A pose in the clip counts as held: the spring already carries the weight there. The part sags or swings when the body tips, speeds up,
stops or turns.

A joint keeps the limits that the recipe gives it, and a knee or an elbow bends only the way it does. Without limits of its own, a tail
or a neck bends every way.

## Read the answer

| Field | What it says |
| --- | --- |
| `pieces` | What each weighs, the most it turns away from the clip and when. `atLimit` is the share of the clip it spends at a limit |
| `pull` | The hardest it pulls on the body, in newtons, and how many times its own weight that is |
| `repeats` | The loop comes back to where it began. If not, `loopGapDeg` was shared out over the loop |
| `insteadOf` | The springs it takes the place of |
| `goesInside`, `belowGround` | How far it goes into the body or the ground |
| `writtenWithinDeg` | How far the saved keys are from what was worked out |
| `next` | What to do about any of this |

## Try it and change it

Look at the candidate with `globberator try DIR/recipe.json --against RECIPE --clip walk`. The change is a row of `motion.corrections`, with a few keys for
each bone. Delete the row to undo it.

Run it again after you change the clip, the shape or the weights. A second run on the same clip and parts replaces its own row. `--id` gives
the row another name.

## What it leaves out

- **Contact.** A swinging part passes through the body and the ground. Clear what is left with `motion clear`, and give that an `--id`
  of its own.
- **Feet that stand.** A swinging leg doesn't keep its foot planted, so use this on limbs that hang or are carried.
- **Balance.** The body does what the clip says, however hard that would be. A heavy tail doesn't push it over.
- **Water and air.** A fin or a feather swings as if in still air without drag.
- **Truth about muscle.** Weights are estimates (see `rig mass`), and `--freq` is your choice, not a measurement.
