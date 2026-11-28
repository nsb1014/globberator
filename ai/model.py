"""Structured model calls for one-shot classification and iterative fitting.

No model or vendor is built in. Each call runs the command named by
GLOBBERATOR_MODEL_COMMAND and exchanges JSON with it (protocol below), so any
model, API or agent harness can be connected with a small adapter script.

Request, written to the command's stdin:
    {"protocol": "globberator-model/1",
     "task": "draft" | "critique" | "refine_shape" | "character_brief",
     "system": "<instructions>",
     "content": [{"type": "text", "text": "..."},
                 {"type": "image", "path": "/abs/path.png", "media_type": "image/png"}, ...],
     "schema": {<JSON Schema the output must satisfy>},
     "max_output_tokens": <int hint>}

Response, the command's stdout:
    {"output": {<object matching schema>},
     "usage": {"input_tokens": <int>, "output_tokens": <int>},   # optional
     "model": "<name for the run report>"}                        # optional

A non-zero exit status is an error; stderr is shown to the user.
"""
import json
import os
import shlex
import subprocess
import tempfile

from PIL import Image

PROTOCOL = "globberator-model/1"
COMMAND_ENV = "GLOBBERATOR_MODEL_COMMAND"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NOT_CONFIGURED = (
    "No model is configured. Set GLOBBERATOR_MODEL_COMMAND to an adapter command that speaks the "
    "globberator-model/1 protocol (see docs/ai-loop.md#connecting-a-model). Paths that need no model: "
    "--init RECIPE --no-llm, --one-shot --brief BRIEF.json, and the pf.py CLI."
)
last_model = None   # "model" reported by the adapter, for run reports


def configured():
    return bool(os.environ.get(COMMAND_ENV, "").strip())


class _Images:
    """Write resized PNG copies of input images for the adapter to read."""

    def __init__(self):
        self.dir = tempfile.TemporaryDirectory(prefix="globberator-model-")
        self.count = 0

    def block(self, path, max_side=1024):
        im = Image.open(path).convert("RGB")
        s = max_side / max(im.size)
        if s < 1:
            im = im.resize((int(im.width * s), int(im.height * s)), Image.LANCZOS)
        self.count += 1
        out = os.path.join(self.dir.name, "image%02d.png" % self.count)
        im.save(out, "PNG")
        return {"type": "image", "path": out, "media_type": "image/png"}


def image_block(path, max_side=1024):
    """A deferred image reference, materialized when the request is sent."""
    return {"type": "image", "source_path": os.path.abspath(path), "max_side": max_side}


RECIPE_GUIDE = """Write version 2 JSON. +Y up, +Z forward. spine: 2-16 rear-to-front
{y,z,w,h} rings (w,h are half-extents). limbs: {uid,u,theta,segments:[[dx,dy,dz],...],
radii:[root,...,tip],tip,tip_params}. motion:"tail" makes a flexible non-supporting chain.
parts: {uid,part,u,theta,params,scale,rot:[degrees],on:"body" or limb uid}.
u runs from rear tip (0) to nose (1); theta=0 at the side, +90 at the back/top, -90 at belly.
Place once: midline single, side paired. Scale and rotation fit a local shape on the animal.
The builder manages ring bindings. Never author bind or a mirror flag.
The output is unpainted clay. Match silhouette, proportions, and sculpted features.
Keep the torso on the spine. Author tails as separate motion:"tail" chains; put tail ornaments on that chain.
Choose broad masses and silhouette before details. Use defaults when unsure."""


def _system(catalog):
    groups = {}
    for part in catalog["parts"]:
        groups.setdefault(part["category"], []).append(part["id"])
    return RECIPE_GUIDE + "\nAvailable families: " + json.dumps(groups, separators=(",", ":"))


DRAFT_SCHEMA = {
    "type": "object",
    "properties": {
        "subject": {"type": "string"},
        "body_plan": {"type": "string", "enum": ["biped", "quadruped", "hexapod", "octopod", "serpent", "bird", "blob", "other"]},
        "view_yaw": {"type": "number", "description": "camera yaw in degrees: 0 = facing the creature's face, 90 = its +X side, -90 its -X side, 180 = from behind"},
        "view_pitch": {"type": "number", "description": "camera elevation in degrees (0 = level, positive = looking down)"},
        "features": {"type": "array", "items": {"type": "object", "properties": {
            "name": {"type": "string"}, "importance": {"type": "integer", "enum": [1, 2, 3]},
            "part": {"type": "string", "description": "library part id used for it, 'body', 'limb', or 'none' if the library cannot express it"},
            "note": {"type": "string"}}, "required": ["name", "importance", "part", "note"], "additionalProperties": False}},
        "recipe_json": {"type": "string", "description": "the complete recipe as a JSON object string"},
    },
    "required": ["subject", "body_plan", "view_yaw", "view_pitch", "features", "recipe_json"],
    "additionalProperties": False,
}

CRITIQUE_SCHEMA = {
    "type": "object",
    "properties": {
        "anatomy_pass": {"type":"boolean","description":"All visible relative placements and attachment seams pass visual inspection against the reference"},
        "anatomy_note": {"type":"string","description":"Describe observed landmark relationships, including eyes, jaw, horns and wing roots where present"},
        "feature_checks": {"type": "array", "items": {"type": "object", "properties": {
            "name": {"type": "string"}, "score": {"type": "number", "description": "0 = missing/wrong, 0.5 = partly, 1 = clearly matches (within the library style)"},
            "issue": {"type": "string"}}, "required": ["name", "score", "issue"], "additionalProperties": False}},
        "ops_json": {"type": "string", "description": "JSON array of recipe ops to apply next (may be empty)"},
        "library_gaps": {"type": "array", "items": {"type": "string"}, "description": "features the library cannot express within its ranges"},
        "done": {"type": "boolean", "description": "true if further edits would not improve recognizability"},
    },
    "required": ["anatomy_pass", "anatomy_note", "feature_checks", "ops_json", "library_gaps", "done"],
    "additionalProperties": False,
}


def _check(value, schema, where="output"):
    """Light structural check so adapter mistakes fail clearly."""
    kind = schema.get("type")
    types = {"object": dict, "array": list, "string": str, "boolean": bool, "integer": int, "number": (int, float)}
    if kind in types and (not isinstance(value, types[kind]) or (kind in ("integer", "number") and isinstance(value, bool))):
        raise RuntimeError(f"model {where} should be {kind}, got {type(value).__name__}")
    if kind == "object":
        missing = [k for k in schema.get("required", ()) if k not in value]
        if missing:
            raise RuntimeError(f"model {where} is missing {', '.join(missing)}")
        for key, sub in schema.get("properties", {}).items():
            if key in value:
                _check(value[key], sub, f"{where}.{key}")
    elif kind == "array" and "items" in schema:
        for i, item in enumerate(value):
            _check(item, schema["items"], f"{where}[{i}]")


def _call(system, content, schema, max_tokens=8192, task="call"):
    """Send one structured request to the configured adapter; return (output, usage)."""
    global last_model
    command = os.environ.get(COMMAND_ENV, "").strip()
    if not command:
        raise RuntimeError(NOT_CONFIGURED)
    images = _Images()
    try:
        blocks = [images.block(b["source_path"], b["max_side"]) if b.get("type") == "image" else b for b in content]
        request = {"protocol": PROTOCOL, "task": task, "system": system, "content": blocks,
                   "schema": schema, "max_output_tokens": max_tokens}
        proc = subprocess.run(shlex.split(command), input=json.dumps(request), capture_output=True, text=True)
    finally:
        images.dir.cleanup()
    if proc.returncode != 0:
        raise RuntimeError(f"model command failed ({proc.returncode}): {proc.stderr.strip()[-2000:]}")
    try:
        reply = json.loads(proc.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError(f"model command did not return JSON: {error}") from error
    if not isinstance(reply, dict) or "output" not in reply:
        raise RuntimeError('model command must return {"output": ..., "usage"?: ..., "model"?: ...}')
    _check(reply["output"], schema)
    last_model = reply.get("model") or last_model
    usage = reply.get("usage") or {}
    return reply["output"], {"input_tokens": int(usage.get("input_tokens") or 0),
                             "output_tokens": int(usage.get("output_tokens") or 0)}


def character_brief(image, *, general=False):
    from globberator.character_brief import LEGACY_SCHEMA, SCHEMA

    content = [image_block(image, 768), {"type": "text", "text": "Return only the character classification."}]
    if not general:
        return _call(
            "Classify the main figure for a neutral-clay game character. An upright human-shaped "
            "figure has two arms and two legs, regardless of stylization. Mark other body plans unsupported. "
            "Judge the figure itself, excluding keychain hardware, stands, handheld objects and background. "
            "Estimate its proportions in a neutral standing pose. Infer occluded anatomy conservatively. "
            "Ignore paint, patterns and facial markings.",
            content, LEGACY_SCHEMA, max_tokens=384, task="character_brief",
        )

    return _call(
        "Classify the main figure for a neutral-clay, rigged creature made in Blender. "
        "Describe its body plan, relative proportions and silhouette-defining anatomy, excluding hardware, "
        "stands, handheld objects, color, paint and background. Use concise visible form names for features "
        "and optional anatomical synonyms in query. Name one feature for each left/right pair at the +X side. "
        "Use distinct features for different pairs of legs. Add one landmark u and theta per body surface "
        "feature based on the reference. For an upright figure, core length runs from hips to crown. "
        "For a horizontal figure, core length runs from rear to nose, including a continuous trunk or tail. "
        "For feet, claws and suckers, refer to their limb feature ID. Classify dolphins, whales and other "
        "vertical-tail-stroke swimmers as axial_vertical, fish with side-to-side tail strokes as axial_lateral, "
        "and swimming with fins or feet as paddling. Use flight for wing-driven flight. Describe occluded "
        "or ambiguous anatomy in uncertainties, and use unsupported when the subject has no usable body plan.",
        content, SCHEMA, max_tokens=2400, task="character_brief",
    )


def draft(ref_image, catalog):
    content = [{"type": "text", "text": "Reference image:"}, image_block(ref_image)]
    content.append({"type": "text", "text":
        "Identify the subject and list its distinguishing features by importance (3 = defines the subject). "
        "Estimate the camera view. Then write a complete recipe that captures it with this library, choosing "
        "the best part for each feature and setting params/scales/positions to match proportions. "
        "Ignore painted markings, garment color, props and background."})
    return _call(_system(catalog), content, DRAFT_SCHEMA, task="draft")


def critique(ref_image, renders, analysis, recipe, scores, warnings, catalog):
    content = [{"type": "text", "text": "Reference image:"}, image_block(ref_image)]
    for label, path in renders:
        content += [{"type": "text", "text": "Current build, %s:" % label}, image_block(path, 512)]
    content.append({"type": "text", "text": json.dumps({
        "features": analysis["features"], "current_recipe": public_recipe(recipe), "available_edits": catalog["ops"], "scores": scores,
        "normalizer_warnings": warnings[:30]}, separators=(",", ":"))})
    content.append({"type": "text", "text":
        "Score only sculpted shape, pose and placement against the reference. "
        "Then propose ops that most improve the weakest high-importance features; prefer part swaps and "
        "placement fixes over tiny numeric tweaks (proportions are also fitted numerically afterwards). "
        "List features the library cannot express as library_gaps."})
    return _call(_system(catalog), content, CRITIQUE_SCHEMA, task="critique")

def public_recipe(recipe):
    r = dict(recipe)
    r["spine"] = [{k: v for k, v in ring.items() if k != "id"} for ring in recipe["spine"]]
    for key in ("parts", "limbs"):
        r[key] = [{k: v for k, v in item.items() if k != "bind"} for item in recipe[key]]
    return r


def refine_shape(reference, views, shape, controls):
    schema = {"type": "object", "properties": {"accept": {"type": "boolean"},
              "shape_json": {"type": "string"}}, "required": ["accept", "shape_json"], "additionalProperties": False}
    content = [image_block(reference)] + [image_block(path, 384) for path in views]
    content.append({"type": "text", "text": json.dumps({"shape": shape, "controls": controls})})
    return _call("Compare the selected part’s form in the reference with the isolated clay front and side views. "
                 "Accept its silhouette or return the revised local shape JSON. Preserve the part or tip type. "
                 "Only edit params, segments, radii or tip_params; placement is handled separately.", content, schema,
                 task="refine_shape")
