# Weight, soft skin and surface plan

Status: planned. Each step is its own draft PR, tried on at least two unlike animals.

A walrus built with the engine reads well as a still. In motion it doesn't look heavy. This plan
covers what it was missing. The tools are general: a seal, a snake, a crocodile, a sleeping dog and
a dewlap need the same ones.

## What the walrus showed

The causes below are a reading of one video, not of its recipe. The clip also moved its limbs in ways that
no skin tool fixes: how a flipper pivots, when it pushes, and what carries the body between pushes. So each
step first tries the controls that exist, and shows the gap with the same recipe before and after.

| Seen in the clip | Cause |
| --- | --- |
| The rear floats above the ice in a crawl, and the belly never flattens | Nothing rests a body on a surface |
| Clips that go below the ground failed `check` | Fixed by a clip's own `ground` times |
| The trunk moves as a stiff cylinder | A loose area swings as one piece, so no wave crosses it |
| Skin doesn't bunch where the neck and trunk bend | A shape can't follow a joint |
| Neck folds look sharp and noisy | Rounded folds take many separate sculpt ops |
| The hide repeats | The only patterns are scales and fur |
| No wet sheen, drips or glow at thin edges | No such material settings |
| Whiskers are even and stiff | A row can't vary or clump its pieces |
| Poses hold too still | No small irregular motion |
| Generated clips suit few animals as they are | Pace and pose don't come from the animal |

## Steps

The first five are about weight and movement in plain clay:

1. **Rest on the ground.** Mark skin that can carry weight. Where a clip presses it into the ground, it
   goes flat and the skin beside it bulges. An op lowers and tilts the trunk until it rests.
2. **Waves through soft skin.** Split a `loose` area into linked patches, so a jolt at one end
   travels to the other and dies away.
3. **Folds that come and go.** Let one of the recipe's `shapes` follow a joint's bend, so skin bunches on the
   inside of a bend. Add one sculpt op that makes a set of broad, rounded folds.
4. **Generated clips as starting points.** Say plainly that they are. Take pace from the animal's size
   and stated speed, tuck the legs in flight, and let the body move in a many-legged walk.
5. **Small irregular motion.** Let any track wander slightly. A loop still closes, and the same recipe
   always gives the same motion.

The last two are optional and stay out of the main clay path:

6. **Uneven rows.** Vary the pieces of a row, such as spines, plates or whiskers, and let them swing one
   after another.
7. **Hide.** Add patterns that don't repeat, a wet layer with streaks, and light through thin edges.

Alongside step 1, the start guide asks for the action's context first: what carries the weight, what pushes and when.
A walk on level ice and a haul-out are different actions. Block those key poses on the bare rig, then look
at the skin.

## Rules

- **Passing the checks doesn't mean it looks natural.** Each step is judged by watching clips at normal speed.
- **Nothing here is on by default.** A recipe that doesn't use a feature builds the same file as before.
- **Findings are notes or warnings.** Only skin that still ends up below the ground fails, as it does now.
- **Standard glTF only for shape and motion.** Joints and morph targets play anywhere. Material extensions
  fall back to the plain material where a viewer lacks them.
- **No simulation in the game.** Everything is worked out when the clip is baked, and repeats exactly.

## How resting works

The skin's flat form is a morph target for each stretch of the body. For a press depth *d*, every
point less than *d* above the lowest one moves up to that height, and the skin beside it moves out to
make room.

That is exact only in the rest pose. A morph is applied before the joints bend the skin, so on a rolled,
bent or tilted trunk its push is no longer straight up, and another point can become the lowest. So
every key is solved on the final posed skin, after the other shapes and springs, for how far up each shape
moves each point there. What is still below the ground is reported, and the ground check measures the
exported file at and between keys on every detail level.

- **Only declared pads carry weight,** and only while the clip says it is on the ground.
- **Between keys nothing is solved.** The check covers the midpoints.
- **Volume is matched roughly, not kept.** The bulge comes from the shape of the section at rest.
- **It fits rounded undersides on level ground.** It won't wrap a belly over an edge or a boulder.

## What stays out

- **Drying and dripping over time.** Animating a material needs an unratified glTF extension. A
  recipe can make a wet and a dry version.
- **Skin that folds over and touches itself.** Bunching shapes suggest it. True contact needs a simulation.
- **Whisker or fur strands.** Hair tools do this better in Blender or a game engine.
- **Lighting and water.** Those belong to the scene.

## What it is based on

These come from search excerpts. The pages couldn't be opened from the build environment, so check one
before leaning on its details.

- Walruses turn their hind flippers forward and walk on them. No measured study of a walrus moving on
  ice turned up.
- Walrus skin is a few centimetres thick, thickest on a male's neck, and marked with creases and folds.
- Correcting ordinary skinning locally to keep volume, without a simulation, is an established method.
- Springs on added bones are a common stand-in for simulated fat. Linking neighbours so that they carry
  a wave is this plan's own step.
- Light through thin surfaces is `KHR_materials_diffuse_transmission`, described as experimental.
  Clearcoat, for a wet sheen, is described as ratified.

Pages the searches returned: [walrus facts, ADFG](https://adfg.alaska.gov/static/education/wns/walrus.pdf),
[walruses, Encyclopedia.com](https://www.encyclopedia.com/science/encyclopedias-almanacs-transcripts-and-maps/walruses-0),
[volume-preserving skinning](https://core.ac.uk/download/50227813.pdf),
[Spring Decomposed Skinning](https://bartuakyurek.github.io/publications/SDS),
[Valve jiggle bones](https://developer.valvesoftware.com/wiki/Jigglebone),
[glTF Transform on diffuse transmission](https://cdn.jsdelivr.net/npm/@gltf-transform/extensions@4.3.0/src/khr-materials-diffuse-transmission/diffuse-transmission.ts),
[glTF extension list, a mirror](https://wallabyway.github.io/Khronos-glTF-repo-GHPages-test/extensions/README.html).
