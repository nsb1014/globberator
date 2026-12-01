# AI loop

The scripts in `ai/` turn a reference image into a recipe. They drive the same CLI and operations as the editor, so the AI never writes mesh data, only recipes. No model is built in: you connect one through an adapter command (see [Connecting a model](#connecting-a-model)). Set `PF_BLENDER` to a Blender executable to run the CLI through Blender instead of the `bpy` module.

## Choose an entry point

| Starting material | Command or guide | Model adapter |
| --- | --- | --- |
| Agent with a target or existing asset | [Agent workflow](../AGENTS.md) | The agent drives the CLI directly |
| Reference image needing a draft and iterative fitting | `python3 ai/globber.py IMAGE --out DIR` | Required for drafting and critique |
| Reference image and starting recipe for numeric fitting | `python3 ai/globber.py IMAGE --init RECIPE --no-llm --out DIR` | None |
| Reference image for one-shot classification | `python3 ai/globber.py IMAGE --one-shot --out DIR` | Required for classification |
| Validated brief ready to compile | `python3 pf.py character BRIEF.json --out DIR` | None |

## Image to creature

```sh
python3 ai/globber.py photo.png --out runs/photo                  # also --iterations, --tolerance, --part-rounds
```

The loop runs as follows:
1. Segment the reference image.
2. Draft a recipe from the part library.
3. Render it and score it. Feature match, silhouette IoU and proportions are weighted 4:3:2.
4. Propose edit operations, then fit proportions numerically.
5. Repeat until the score reaches the tolerance or stops improving.

For each identified feature, the loop reads that family's controls and critiques isolated views before fitting the assembly. `--part-rounds` sets that revision budget. Exports happen only after the assembled creature passes visual review. The run writes the best recipe, a rigged GLB with baked clips, previews, and `report.json`, which holds the scores, history and library gaps.

Numeric fitting only, with no model calls:

```sh
python3 ai/globber.py photo.png --out runs/x --init RECIPE.json --no-llm --accept "checked the review views"
```

`--accept` records your visual review so the run can export. Without it, the run stops after writing the recipe and review views.

## One-shot characters

For an upright humanoid, one classification request produces a rigged clay character:

```sh
PF_BLENDER=blender python3 ai/globber.py reference.png --one-shot --out out/character
```

With an existing brief and an image, add `--brief brief.json` to the one-shot command to skip classification. The wrapper still opens the image. With the brief alone, run `python3 pf.py character BRIEF.json --out DIR`. The [brief schema](../globberator/character_brief.py) defines the accepted fields.

The compiler handles proportions, paired limbs, face, hair, footwear and rigging. It writes:
- `character.glb`: neutral clay with skin weights and baked clips
- `character.blend`: the editable Blender file
- `recipe.json`, `preview.png`, and `report.json`, which lists the clips and root travel. The one-shot wrapper also saves `character-brief.json` and adds classification metadata to the report

Changing the head fraction recomputes the body proportions and attachment positions. The recipe's `scale` controls resize joint chains together with their hands or footwear.

`--one-shot --general`, or a version 2 brief, is the experimental general path. The brief records the body plan, proportions, locomotion profile and desired features by host, function and silhouette. The compiler reports features it couldn't resolve, and produces Blender actions, a .blend and an animated GLB.

## Benchmarks

```sh
python3 ai/benchmark.py --recipes A.json B.json              # known-answer numeric fit, no API key
python3 ai/benchmark.py --reference held-out.png --out runs/held-out
python3 ai/benchmark.py --held-out index.json --out out/held-out
```

- **Known-answer fit:** each given recipe is rendered as a reference, perturbed, and fitted back. The report shows the recovered silhouette and knob error.
- **`--reference`:** runs a fresh draft on a held-out image and reports first-pass validity, edit turns, renders and token usage. Artistic acceptance still needs a person to look at the renders.
- **`--held-out`:** aggregates a frozen, annotated reference set. The index maps each case to reference, candidate and incumbent views and their review evidence. A case can declare `required_views`, a `validation_report` and `accepted_families`. The report covers rig validity, likeness, joint first-pass results and top-five retrieval separately.

`python3 -m globberator.asset_validation held-out.json --out fidelity.json` writes a fidelity report from reference and rendered masks, independently marked landmarks and a visual review record. Missing evidence stays pending.

## Connecting a model

Set `GLOBBERATOR_MODEL_COMMAND` to a command that speaks the `globberator-model/1` protocol. That command can be a small script around any model API, a local model server, or an agent harness. For each request, the loop runs the command once, writes a JSON request to its stdin, and reads one JSON reply from its stdout.

```sh
export GLOBBERATOR_MODEL_COMMAND="python3 /path/to/my_adapter.py"
```

Request:

```json
{"protocol": "globberator-model/1",
 "task": "draft | critique | refine_shape | character_brief",
 "system": "instructions",
 "content": [{"type": "text", "text": "..."},
             {"type": "image", "path": "/tmp/.../image01.png", "media_type": "image/png"}],
 "schema": {"type": "object", "...": "JSON Schema the output must satisfy"},
 "max_output_tokens": 8192}
```

Reply:

```json
{"output": {"...": "an object matching schema"},
 "usage": {"input_tokens": 0, "output_tokens": 0},
 "model": "name shown in run reports"}
```

`usage` and `model` are optional. Images are PNG copies that exist only for the duration of the call; the adapter reads or encodes them as its model requires. A non-zero exit status is an error, and stderr is shown to the user. The loop checks the reply's structure against the schema, so adapter mistakes fail clearly. The models you connect need to accept images and return structured JSON.

[tests/ai/stub_adapter.py](../tests/ai/stub_adapter.py) is a minimal adapter that returns canned replies and checks every request against the protocol. `python3 -m unittest tests/ai/test_model_protocol.py` runs the protocol tests.
