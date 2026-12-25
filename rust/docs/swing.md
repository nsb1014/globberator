# Swing with real weight

`motion swing` lets a tail, a neck, an ear, a trunk or a limp limb swing in a clip as solid pieces of their real weight. It solves the
physics once and writes the result into the recipe as an ordinary change you can edit. The rest of the creature keeps to its clip.

```sh
globberator motion swing RECIPE --clip walk --part tail --out DIR
globberator motion swing RECIPE --clip carried --part fore_L --limp --out DIR
globberator motion swing RECIPE --clip carried --part fore --limp --hits body,ground --out DIR
globberator motion swing RECIPE --clip hang --held hand_L --out DIR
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
| `--most` | The most any joint turns away from the clip, in degrees. 60, or no limit with `--limp`. With `--held` it is 60 for both |

A bigger body swings slower. A limp part that is 1 m long swings about 0.6 times in a second, one of 25 cm 1.2 times, and one of 4 m
0.3 times. For a part with some muscle in it, try two to four times that. The clip's pace matters too: near the pace of the steps a part swings
widest, well below it the part lags, and well above it the part follows. Set the creature's size first, with `scale.metersPerUnit`.

A pose in the clip counts as held: the spring already carries the weight there. The part sags or swings when the body tips, speeds up,
stops or turns.

A joint keeps the limits that the recipe gives it, a cone as a cone, and a knee or an elbow bends only the way it does. Without limits of
its own, a tail or a neck bends every way. A clip that is past a limit already may stay there but goes no further.

## Let the whole body hang or give way

`--held` turns it round: what you name stays where the clip has it, within a tolerance, and the whole body hangs from it, or stands on it. Use it in place of
`--part`, for a body that hangs from a branch by its hands, one that is carried by its neck, or one that gives way on its feet as the floor jerks.
Name a limb to hold its last bone, or a bone. A name without `_L` or `_R` holds both sides.

First make a clip that puts what is held where it should be, at the right height, and moves it if whatever it holds moves. Then the body follows.

| Set | What the body does |
| --- | --- |
| `--freq 2` | Keeps its pose and sways a little |
| `--freq 1` | Gives way more. Off to one side of the hand, it swings some of the way down |
| `--within 0.001` | How far a held bone may stray, in metres, before the answer is refused. 0.002 of the creature's size unless you say otherwise. It may turn by 1 degree |
| `--limp` | Hangs straight down, with every joint loose. Set limits for its joints, or a lower `--most`, or it folds up as no body does |

A pose that the hands could hold by pushing and pulling alone stays as it is. They don't twist, so one that leans out from a single hand sinks
towards hanging straight, as far as `--freq` lets it.

It holds for the whole clip, so make a clip of its own for the part where it holds on. Nothing pushes back on a body that is held, so `--hits`
doesn't go with it. `--held` moves the body as well as its joints: that is `moves` in its row of `motion.corrections`, in recipe units along the axes
of the bone's parent. A clip that plays once begins with the body hanging still from its hands, going along at their speed and not turning.
[`motion balance`](balance.md) `--held` on the saved recipe says what each hand and each joint carries.

It is the bone that stays. Skin near its joint bends with what is above it, and `skinMovesM` says by how much. Name a bone further from the joint if that
shows. The saved clip is measured at every frame and halfway. A quick clip may be fine at its frames and stray between them, which a
higher `motion.fps` mends.

The hands hold however hard that is, and a foot that is held pulls on the ground as well as it pushes. `motion balance` without `--held` says whether
feet alone could do it.

## Let it land on something

Nothing pushes back unless you name it. `--hits body,ground` makes the body and the ground solid to what swings, so a limp limb comes to lie on
them. Name parts as `motion touch` does: a part, both of a pair, `bone:NAME`, or several joined by commas. Name the swinging part itself, as in
`--part ear --hits head,ear`, and its pieces and its mirror push on each other too.

| Option | What it does |
| --- | --- |
| `--hits` | What pushes back |
| `--gap` | Metres to keep from it. Less than 0 lets it sink in, as into soft flesh. 0 unless you say otherwise |
| `--friction` | 0 slides, 0.5 is about dry skin, 1 is rubber. 0.5 unless you say otherwise |

The solver uses simple shapes without hollows, one for the skin that each bone leads. The report then measures the skin of the saved clip, so read
`hits.skin` and not the shapes. `contact.png` shows the shapes, the skin and the clip as it was, at the hardest pushes.

| Field in `hits` | What it says |
| --- | --- |
| `pushes` | Which bone hit what, when, and `mostFrameN`, the hardest push in newtons as a mean over one frame. A knock is harder for a moment. It comes from the simple shapes and leaves out friction |
| `skin` | The deepest the skin goes in now and before. `apartWhilePushedM` is the narrowest and the widest gap while the shapes push, to compare with `--gap`. `itsOwn` names other pieces of the same part |
| `met` | `false` if nothing was hit |
| `passThroughAsThin` | Skin that is too thin or too small to make a solid of, so it can't push |
| `passThroughAsJoined` | Skin beside a join, which can't push. Skin folds there as it does at any joint |
| `passThroughAsBuried` | Shapes that lie too deep in each other at rest to tell which way is out |

If skin still goes in, `next` gives a `--gap` to run it again with. Two shapes that overlap at rest may stay that deep, but go no deeper.

In a loop, a part that strikes something may be thrown another way each round and never repeat, and is then refused. A limp part does this most.
Hold it a little with `--freq 1`, raise `--damping`, or use a clip that plays once. What only slips a little is closed by hand: `loop.settled` is
then `false`, `closedByDeg` says by how much, and its pushes are those of one round and not of a steady loop.

The skin is measured on the full clay. Check the detail levels of the built file with `motion touch GLB --between A,B --lod all`. A big crowd of parts that
keep meeting is given up after about 20 seconds, so name only what they can reach.

What it hits doesn't move or give way, and nothing bounces.

## What throws it

What carries the part is taken from the finished clip: the path it travels, springs on the bones above, and roots that glide. So you can
name only the end of a tail, and it rides on what the rest of the tail does.

| Clip | What the part feels |
| --- | --- |
| In place, or a loop that goes straight on | The body's own movement. Going straight on at one speed throws nothing |
| A loop that turns, or drifts to a side | Its path as well, so a tail swings out from the turn |
| A clip that plays once | Its path, with each start and stop. One that begins on the way was on its way before |

A loop runs round until it repeats by itself. One that never settles is refused, with how far off it is. Raise `--damping`, or move `--freq`
away from the pace of the loop. A `--most` much smaller than the swing does this too, as the part strikes it and glances off another way
each round. Raise `--freq` for a smaller swing, and keep `--most` for the odd jerk.

## Read the answer

| Field | What it says |
| --- | --- |
| `pieces` | What each weighs, the most it turns away from the clip and when. `atLimit` is the share of the clip it spends at a limit. `takenAsFixed` names bones that move on it but were weighed as if they didn't |
| `pull` | The hardest it pulls on the body, in newtons, and how many times its own weight that is. With `--held` it is the pull on all that is held: `most` in the simulation, and `savedMost` in the saved clip. If they differ much, trust the saved one, and look at `solverPutBackDeg` |
| `held` | With `--held`, for each bone that is held in the saved clip: how far it strays and turns, how far its skin moves, and when each is most. `heldWithin` is what was allowed |
| `bodyMoves` | With `--held`: how far the body goes from where the clip has it, and when |
| `loop` | With `--held`, `--hits` or `--medium`: how closely the last two rounds repeat, and with `--held` how far the ends of the saved clip are apart |
| `body` | Where the clip takes the body, and how closely that was followed |
| `roundsToRepeat` | How many rounds the loop took to repeat |
| `insteadOf` | The springs it takes the place of |
| `saved` | The saved recipe, posed again at every frame and halfway between: how far it is from what was worked out, and past a limit. `solverPutBackDeg` is the most the solver went past a limit before it was put back. If that is more than a degree or two, raise `--damping` or `--freq` |
| `hits` | What it met, if `--hits` names something. See above |
| `contact` | A quick look for parts that go into the body or the ground, for what `--hits` doesn't cover. See below |
| `next` | What to do about any of this |

## Try it and change it

Look at the candidate with `globberator try DIR/recipe.json --against RECIPE --clip walk`. The change is a row of `motion.corrections`, with a few keys for
each bone. Delete the row to undo it.

Run it again after you change the clip, the shape or the weights. A second run on the same clip and parts replaces its own row. `--id` gives
the row another name.

## What it leaves out

- **Contact you didn't ask for.** Without `--hits`, a swinging part passes through the body and the ground. `contact` only looks at the full mesh at each frame, and at the
  ground only while the clip says it is on it. Measure the candidate with [`motion touch`](touch.md) and `motion audit`. Clear what is left with
  `motion clear`, and give that an `--id` of its own.
- **Soft contact.** Shapes are rigid. Skin that should dent needs a soft area as well: see [soft skin](soft.md).
- **Skin that can't be weighed.** An open sheet, or a skin that crosses itself, holds no sure weight, so a part with one is refused. Close
  it, or give the part a `mass` in `physics.parts`.
- **Joints that slide.** A bone that slides on another swinging bone, or changes size, is refused.
- **Feet that stand.** A leg that is named with `--part` doesn't keep its foot planted. Use `--held` on the feet to let the body give way on them.
- **Balance.** The body does what the clip says, however hard that would be. A heavy tail doesn't push it over. [`motion balance`](balance.md) says whether the whole would.
- **Water and air.** A fin or a feather swings as if in still air without drag.
- **Truth about muscle.** Weights are estimates (see `rig mass`), and `--freq` is your choice, not a measurement.

## Optional water or air loads

Start from an authored free-motion clip, not a gait to be generated. Use
[motion fluid](fluid.md) first to see estimated pressure, buoyancy and
which parts carry the load. Then, only if it helps a selected flexible
part, try:

```sh
globberator motion swing RECIPE --clip swim --part fin --medium water --in-place --velocity 0,0,1 --out DIR
globberator motion swing RECIPE --clip fly --part wing --medium air --in-place --flow 0,0,-3 --freq 3 --damping 0.7 --out DIR
```

`--medium water|air` enables the one-way load bake. The optional `--density`
(kg/m³), `--normal`, `--tangent`, `--flow` (world m/s), `--columns` and
`--voxel` use the same definitions as the fluid diagnosis (swing defaults to 240 volume columns, preserving its ordinary mass estimate). For clips that
only give a nominal speed, choose `--in-place` and an explicit
`--velocity X,Y,Z` (m/s; zero if omitted). Recorded world journeys are otherwise
used; authored local tracks still play. A rotating world lap is refused,
since repeated world pressure in a fixed current would not generally match.
This first bake does not combine `--hits`, `--held`, grounded intervals, held,
planted, locked or balance-support motion with fluid. Skin with uncertain
closed volume/mass or changing bone scale is refused. Refine the rig or
measure only. All chosen pieces must be adequately represented by solid
linked lumps; if a descendant moves independently, name that bone too.

The solver samples the finished unsprung **reference** skin on every
interval and maps pressure and rest-volume buoyancy to the nearest
selected ancestor exactly once. It transforms moment from the body COM
to each reference link's COM, then applies world force at the moving
simulated COM plus that free moment. The powered tracking motor counters **effective weight** (gravity less known
rest-volume buoyancy), in the same upright-carrier reference convention as
ordinary swing. It does not cancel pressure or tangential drag. The actual
buoyancy force is applied once, not again by the motor. A limp link receives
no weight compensation. Mass and displaced-volume centres need not coincide:
even equal total weight and buoyancy can create a couple. The kinematic carrier follows its
authored motion: its own fluid loads are reported, not solved. Reported
carrier pull subtracts the impulse exerted by fluid on simulated links.
For a one-shot clip the first wrench is held constant during initial
settling; any remaining motion at the end is reported. Loops must converge
under the prescribed repeated load rather than merely close their keys.

The usual editable correction ID is used, replacing its own previous
answer (not accumulating another swing). Report `fluid.reference` is
the frozen one-way estimate used by the solver; `fluid.candidate` is
a fresh fluid diagnosis of the rebuilt answer, including signed changes
in load and estimated missing external force. The second estimate does not feed back into the answer. The **extra swing itself meets no dynamic
fluid drag** in this one-way approximation: raise `--damping` if you want a
water-damped response. `trackingBuoyancy` reports the effective weight and
separate centres used by the powered motor. `appliedSelectedImpulseNs` distinguishes
the actual external impulse from carrier effort. `savedSkin` measures
posed dense skin displacement; review the candidate's all-LOD skin,
contacts, and natural motion at normal speed before keeping it.
This is not CFD, true aerodynamic lift, a swimming/flying controller,
or a self-consistent simulation. No work is added to ordinary previews.
