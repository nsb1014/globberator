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
    attempts = []
    for size in (256, 512, 1024):
        try:
            result = run(binary, "build", path, "--out", work, "--texture", str(size), "--ao-rays", "8")
            break
        except RuntimeError as exc:
            if size == 1024 or "cannot pack" not in str(exc) or "UV charts" not in str(exc):
                raise
            attempts.append(dict(texture=size, diagnostic=str(exc).strip()))
    # The seam-preserving simplifier can reach the same floor twice.
    # Preserve that observation and spend the middle level above the floor.
    high, middle, low = result["lods"]
    budget = {}
    if high > middle == low:
        budget["defaultTriangles"] = result["lods"]
        budget["requestedTriangles"] = [high, ((high + low) // 4) * 2, low]
        result = run(binary, "build", path, "--out", work, "--texture", str(size),
                     "--ao-rays", "8", "--lods", ",".join(map(str, budget["requestedTriangles"])))
    high, middle, low = result["lods"]
    assert high > middle > low > 0, result["lods"]
    data = Path(result["glb"]).read_bytes()
    chunk_size, = struct.unpack_from("<I", data, 12)
    doc = json.loads(data[20:20 + chunk_size])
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
    return dict(clip=clip, texture=size, smallerAtlases=attempts, **budget,
                lodVertices=counts, triangles=result["lods"],
                framesPerLod=4, validation=result["validation"],
                glbSha256=hashlib.sha256(data).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("matrix", type=Path)
    parser.add_argument("--family", action="append")
    args = parser.parse_args()
    failures = 0
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        template = work / "template.json"
        legacy = Path(__file__).resolve().parents[1] / "crates/gb-tools/tests/fixtures/legacy/quadruped.recipe.json"
        template.write_text(legacy.read_text())
        base = json.loads(template.read_text())
        for row in json.loads(args.matrix.read_text())["rows"]:
            if row["kind"] not in {"limb", "core"} or (args.family and row["id"] not in args.family):
                continue
            try:
                report = check(args.binary, work, base, row["id"], row["kind"])
            except (AssertionError, KeyError, ValueError, RuntimeError) as exc:
                failures += 1
                report = dict(error=repr(exc)[:500])
            print(json.dumps(dict(family=row["id"], **report)), flush=True)
    raise SystemExit(bool(failures))
