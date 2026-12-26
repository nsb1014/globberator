"""Globberator Blender tool entry point (use the compiled globberator CLI for engine commands).

    python3 blender_tools.py <command> ...            (pip install bpy numpy scipy pillow)
    blender -b --python-exit-code 1 -P blender_tools.py -- <command> ...   (a regular Blender install)
    python3 blender_tools.py glb ...                  (import or compare GLBs: see docs/glb-import.md)
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else sys.argv[1:]

if args[:1] == ["rust"]:
    print("Use the compiled globberator CLI directly for engine commands. "
          "From a source checkout, build once with cargo build --locked --release "
          "--manifest-path rust/Cargo.toml -p gb-cli. "
          "Put globberator on PATH or use rust/target/release/globberator by absolute path. "
          "For Blender, use python3 blender_tools.py handoff or python3 blender_tools.py bake-controls.", file=sys.stderr)
    code = 2
elif args and args[0] in ("handoff", "bake-controls"):
    from globberator import handoff_cli
    code = handoff_cli.main(args)
elif args[:1] == ["glb"]:
    # `python3 blender_tools.py glb compare` and `verify` run without Blender; only `python3 blender_tools.py glb import` imports bpy.
    from globberator import glb_import  # noqa: E402
    code = glb_import.main(args[1:])
else:
    from globberator import cli  # noqa: E402
    code = cli.main(args)
if code:
    sys.exit(code)
