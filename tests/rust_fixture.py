"""Build a small Rust test asset at test time instead of committing GLBs.

`globberator new` writes the quadruped template, which builds and animates as is.
A coarse voxel keeps it small and fast (about 4,000 triangles, a second to build).
It still has what the handoff checks need: walk, trot and run keyed between
30 fps frames, idle and sniff on the grid, clip and scene extras, socket bones,
vertex colours and an edge shared by more than two triangles.
"""
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from globberator import rust  # noqa: E402

NAME = "critter"


def binary():
    """The Rust binary from GLOBBERATOR_RS_BIN, or None."""
    try:
        return rust.preflight(None, need_ffmpeg=False)["binary"]["path"]
    except rust.Failure:
        return None


def build(exe, out):
    """Write recipe.json, dense/critter.glb and game/critter.glb under `out`; return (dense, game)."""
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    recipe = out / "recipe.json"
    rust.call(exe, "new", "--out", recipe, "--name", NAME)
    dense = rust.call(exe, "build", recipe, "--dense", "--voxel", "0.045", "--out", out / "dense")["glb"]
    game = rust.call(exe, "build", recipe, "--voxel", "0.045", "--lods", "2000,1000,500", "--texture", "128",
                     "--out", out / "game")["glb"]
    return Path(dense), Path(game)
