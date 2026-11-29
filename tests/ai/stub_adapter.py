"""Stub model adapter for protocol tests. Returns canned output; never calls a model.

Behaviour is chosen by STUB_ADAPTER_MODE: ok (default), invalid, fail or text.
Every request is checked against the globberator-model/1 protocol first.
"""
import json
import os
import sys

request = json.load(sys.stdin)
assert request["protocol"] == "globberator-model/1", request.get("protocol")
assert request["task"] in ("draft", "critique", "refine_shape", "character_brief"), request["task"]
assert isinstance(request["system"], str) and isinstance(request["schema"], dict)
for block in request["content"]:
    if block["type"] == "image":
        assert os.path.isfile(block["path"]) and block["media_type"] == "image/png", block
    else:
        assert block["type"] == "text" and isinstance(block["text"], str), block

mode = os.environ.get("STUB_ADAPTER_MODE", "ok")
if mode == "fail":
    print("stub adapter failure", file=sys.stderr)
    sys.exit(2)
if mode == "text":
    print("not json")
    sys.exit(0)

CANNED = {
    "character_brief": {"body_plan": "humanoid", "style": "cartoon", "head_fraction": .3,
                        "face": "round", "eyes": "round", "hair": "short", "feet": "shoes"},
    "refine_shape": {"accept": True, "shape_json": "{}"},
    "critique": {"anatomy_pass": True, "anatomy_note": "stub", "feature_checks": [],
                 "ops_json": "[]", "library_gaps": [], "done": True},
    "draft": {"subject": "stub", "body_plan": "blob", "view_yaw": 30, "view_pitch": 15, "features": [],
              "recipe_json": json.dumps({"format": "polyforge.recipe", "version": 2, "name": "Stub"})},
}
output = CANNED[request["task"]]
if mode == "invalid":
    output = {}
print(json.dumps({"output": output, "usage": {"input_tokens": 11, "output_tokens": 7}, "model": "stub"}))
