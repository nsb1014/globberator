"""Command line for the Blender side: open, view, audit and export models.

Creatures are built by the compiled Rust engine (`globberator`). These commands work on any
GLB or Blender scene.
"""
import argparse
import json
import os
from pathlib import Path
import sys



def _load(path):
    return json.loads(Path(path).read_text())


def cmd_audit(a):
    from . import asset_audit
    options = _load(a.expectations) if a.expectations else {}
    report = asset_audit.read_artifact(Path(a.artifact), a.expect_clip, options, a.frame_step,
                                       a.fps, a.min_ratio, a.max_ratio, _load(a.rig_checks) if a.rig_checks else {},
                                       a.min_edge_fraction, a.clip, strict=a.strict, surface_strain=a.surface_strain)
    Path(a.out).parent.mkdir(parents=True, exist_ok=True)
    motion = sorted(name for name in (a.expect_moving or ())
                    if report["clips"].get(name, {}).get("playback") != "moving")
    report["missing_motion"] = motion
    if motion:
        report["status"] = "needs review"
    Path(a.out).write_text(json.dumps(report, indent=1) + "\n")
    print(json.dumps({"report": a.out, "status": report["status"], "missing_clips": report["missing_clips"],
                      "unexpected_clips": report["unexpected_clips"], "missing_motion": motion,
                      "clips": audit_summary(report)}))
    if a.strict and (report["status"] != "measured" or not report["clips"] or not report["bind"]["meshes"]
                     or report["bind"]["missing_expected"]
                     or any(m["unweighted"] for m in report["bind"]["meshes"].values())):
        return 4


def audit_summary(report):
    """Per clip: stretched and compressed edge counts, worst ratios, ground hits and the worst bones."""
    out = {}
    for name, c in (report.get("clips") or {}).items():
        if not isinstance(c, dict):
            continue
        episodes = [e for shell in (c.get("strain_episodes") or {}).values() for e in shell]
        episodes.sort(key=lambda e: -max(e.get("ratio", 1), 1 / max(e.get("ratio", 1), 1e-6)))
        out[name] = {"playback": c.get("playback"), "stretched": c.get("stretched_edges"),
                     "compressed": c.get("compressed_edges"), "max_ratio": c.get("max_edge_ratio"),
                     "min_ratio": c.get("min_edge_ratio"),
                     "ground_hits": len((c.get("ground") or {}).get("hits", [])),
                     "worst": [[e.get("bone_hint"), round(e.get("ratio", 0), 2), e.get("peak_frame")]
                               for e in episodes[:4]]}
        if "surface_strain" in c:
            out[name]["surface_peaks"] = {mesh: {kind: peak["frame"] for kind, peak in data["peaks"].items()}
                                          for mesh, data in c["surface_strain"].items() if data["peaks"]}
    return out


def cmd_look(a):
    from . import toolkit
    _open_scene(a.file)
    clip, seconds = None, 0.0
    if a.clip:
        clip, _, t = a.clip.partition("@")
        seconds = float(t or 0)
    views = ([v.strip() for v in a.views.split(";")] if ";" in a.views else
             [v.strip() for v in a.views.split(",")] if all(v.strip() in toolkit.VIEWS for v in a.views.split(","))
             else [a.views.strip()])
    if a.frames and (a.frames < 2 or not clip or "@" in a.clip):
        raise ValueError("--frames needs at least 2 frames and --clip NAME without a timestamp")
    if a.size < 16:
        raise ValueError("--size must be at least 16 pixels")
    paths = toolkit.look(a.out, views=views, clip_name=clip, seconds=seconds,
                         reference=a.ref, size=a.size, frames=a.frames)
    print(json.dumps({'renders': paths}))


def cmd_ship(a):
    from . import toolkit
    if not a.file.lower().endswith('.blend'):
        raise ValueError('ship expects an editable .blend scene')
    _open_scene(a.file)
    stem = a.name or os.path.splitext(os.path.basename(a.file))[0]
    result = toolkit.ship(a.out, stem, formats=tuple(a.formats.split(",")), exact=a.exact)
    print(json.dumps(result))


def _open_scene(path):
    import bpy
    if path.lower().endswith((".glb", ".gltf")):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=os.path.abspath(path))
    else:
        if not path.lower().endswith(".blend"):
            raise ValueError("look expects .blend, .glb or .gltf")
        bpy.ops.wm.open_mainfile(filepath=os.path.abspath(path), load_ui=False, use_scripts=False)


def build_parser():
    ap = argparse.ArgumentParser(prog="python3 blender_tools.py", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    # blender_tools.py dispatches these itself; keep the top-level help discoverable.
    sub.add_parser("handoff", help="export a recipe with the compiled CLI and open it in Blender")
    sub.add_parser("bake-controls", help="bake additive FK controls into a deform-only scene")
    sub.add_parser("glb", help="open a skinned GLB as an editable scene, compare GLBs (python3 blender_tools.py glb --help)")
    s = sub.add_parser("look", help="render reference views or a clip contact sheet from an existing asset")
    s.add_argument("file", help=".blend, .glb or .gltf")
    s.add_argument("--out", required=True)
    s.add_argument("--ref", help="optional reference image for the contact sheet")
    s.add_argument("--views", default="threequarter,side,front,top", help="comma-separated names, or semicolon-separated names and yaw,pitch pairs")
    s.add_argument("--clip", help="NAME or NAME@SECONDS")
    s.add_argument("--frames", type=int, default=0, help="sample this many frames of --clip NAME")
    s.add_argument("--size", type=int, default=640, help="render width in pixels")

    s = sub.add_parser("ship", help="export a Blender scene's skinned mesh and baked clips")
    s.add_argument("file", help="editable .blend with one armature and clips on named NLA tracks")
    s.add_argument("--out", required=True)
    s.add_argument("--name", help="output stem; defaults to the source file's stem")
    s.add_argument("--formats", default="glb,blend", help="comma-separated: glb, blend")
    s.add_argument("--exact", action="store_true",
                   help="write clip keys at their own times and custom properties as extras (scenes from python3 blender_tools.py glb import)")

    s = sub.add_parser("audit", help="sample a saved rig or reimport an exact GLB")
    s.add_argument("artifact")
    s.add_argument("--out", required=True)
    s.add_argument("--clip", action="append", help="measure only these clips (default: all)")
    s.add_argument("--surface-strain", action="store_true",
                   help="locate connected patches of area loss and principal stretch per mesh")
    s.add_argument("--min-edge-fraction", type=float, default=.0005, help="minimum rest edge / mesh diagonal")
    s.add_argument("--expect-clip", action="append", help="declare the exact clip inventory, one name per flag")
    s.add_argument("--expect-moving", action="append", help="clip that must move the skin (repeatable)")
    s.add_argument("--strict", action="store_true", help="exit 4 after writing the report if delivery/binding/playback checks fail; strain is diagnostic")
    s.add_argument("--expectations", help="build-local JSON keyed by clip name")
    s.add_argument("--rig-checks", help="JSON with expected bones and controlled section bends")
    s.add_argument("--frame-step", type=float, default=2.0, help="sample every N frames (default: 2; use 1 for every frame)")
    s.add_argument("--min-ratio", type=float, default=.35)
    s.add_argument("--max-ratio", type=float, default=2.)
    s.add_argument("--fps", type=int, default=30, help="timeline fps for GLB import")
    return ap


def main(argv=None):
    a = build_parser().parse_args(sys.argv[1:] if argv is None else list(argv))
    return globals()["cmd_" + a.cmd](a) or 0
