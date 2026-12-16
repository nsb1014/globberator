"""Check the default native hosts on reimport of every shipped game LOD."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tempfile

from native_export_sweep import fixture, run


def check(binary, work, base, family, kind):
    recipe, clip = fixture(base, family, kind, {})
    path = work / "recipe.json"
    path.write_text(json.dumps(recipe))
    result = run(binary, "build", path, "--out", work, "--texture", "256", "--ao-rays", "8")
    data = Path(result["glb"]).read_bytes()
    size, = struct.unpack_from("<I", data, 12)
    doc = json.loads(data[20:20 + size])
    assert result["validation"]["errors"] == 0 and not result["missingClips"], result
    assert [a["name"] for a in doc["animations"]] == [clip]
    nodes = [n for n in doc["nodes"] if "mesh" in n]
    assert len(nodes) == len(result["lods"]) == 3
    counts = []
    for level, node in enumerate(nodes):
        assert doc["skins"][node["skin"]]["joints"]
        primitive, = doc["meshes"][node["mesh"]]["primitives"]
        attrs = primitive["attributes"]
        vertices = doc["accessors"][attrs["POSITION"]]["count"]
        for key in ("NORMAL", "TEXCOORD_0", "WEIGHTS_0", "JOINTS_0"):
            assert doc["accessors"][attrs[key]]["count"] == vertices
        material = doc["materials"][primitive["material"]]
        pbr = material["pbrMetallicRoughness"]
        for texture in (pbr["baseColorTexture"], pbr["metallicRoughnessTexture"], material["normalTexture"]):
            image = doc["images"][doc["textures"][texture["index"]]["source"]]
            assert doc["bufferViews"][image["bufferView"]]["byteLength"] > 0
        frames = run(binary, "render", "--glb", result["glb"], "--out", work / str(level),
                     "--clip", clip, "--lod", str(level), "--frames", "4",
                     "--size", "160x120", "--views", "three_quarter")
        assert len(frames["files"]) >= 4, frames
        counts.append(vertices)
    return dict(clip=clip, lodVertices=counts, triangles=result["lods"],
                framesPerLod=4, validation=result["validation"],
                glbSha256=hashlib.sha256(data).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("matrix", type=Path)
    args = parser.parse_args()
    failures = 0
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        template = work / "template.json"
        run(args.binary, "new", "--template", "quadruped", "--out", template)
        base = json.loads(template.read_text())
        for row in json.loads(args.matrix.read_text())["rows"]:
            if row["kind"] not in {"limb", "core"}:
                continue
            try:
                report = check(args.binary, work, base, row["id"], row["kind"])
            except (AssertionError, KeyError, ValueError, RuntimeError) as exc:
                failures += 1
                report = dict(error=repr(exc)[:500])
            print(json.dumps(dict(family=row["id"], **report)), flush=True)
    raise SystemExit(bool(failures))
