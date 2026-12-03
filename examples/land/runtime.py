"""Install this example's private sculpts into an isolated, pinned Globberator tree."""
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile

REVISION = "5e8d8df0c10c04b9d4f05fe074ad286146258b33"
here = Path(__file__).resolve().parent
checkout = here.parents[1]
dest = Path(sys.argv[1]).resolve()
if dest == checkout or checkout in dest.parents:
    raise SystemExit("Choose a separate runtime outside the source checkout.")
dest.mkdir(parents=True, exist_ok=True)
marker = dest / "framework-revision.txt"
if any(dest.iterdir()) and (not marker.is_file() or marker.read_text().strip() != REVISION):
    raise SystemExit("Use an empty runtime directory or one prepared by this example.")
with subprocess.Popen(["git", "-C", str(checkout), "archive", REVISION], stdout=subprocess.PIPE) as proc:
    with tarfile.open(fileobj=proc.stdout,mode="r|") as tar:
        tar.extractall(dest,filter="data")
    if proc.wait():
        raise RuntimeError("Could not unpack the pinned framework.")
marker.write_text(REVISION+"\n")
module = dest/"globberator"
shutil.copy2(here/"head.py",module/"parts/beagle_head.py")
shutil.copy2(here/"beagle_body.py",module/"beagle_body.py")
for name in ("weights.py", "nape.py", "fore_shape.py", "hind_shape.py"):
    shutil.copy2(here/name,module/name)


def patch_once(path, anchor, replacement):
    source = path.read_text()
    matches = source.count(anchor)
    if matches != 1:
        raise ValueError(f"{path}: expected one {anchor!r} anchor, found {matches}")
    path.write_text(source.replace(anchor, replacement, 1))


catalog = module/"catalog.py"
patch_once(catalog, "\nBY_ID = ", "\nfrom .parts.beagle_head import PARTS as beagle_heads\nPARTS += beagle_heads\nBY_ID = ")
builder = module/"builder.py"
patch_once(builder,
    '    if src.get("construction") == "metaball":',
    '    if any(part.get("part") == "beagle_head" for part in src.get("parts", [])):\n'
    '        from .beagle_body import BeagleBuilder\n'
    '        return BeagleBuilder(src, quality).build(collection)\n'
    '    if src.get("construction") == "metaball":')
# The shoulder's torso carrier spans several spine bones. Match the curated
# four-action export and retain every supported source influence at the join.
exporter = module/"export.py"
patch_once(exporter, "export_skins=True,", "export_skins=True, export_all_influences=True,")

subprocess.run([sys.executable, str(here/"motion/prepare.py"), str(dest)], check=True)
shutil.copy2(here/"paw.py",module/"beagle_paw.py")
feet = module/"parts/research_legs.py"
patch_once(feet,
    "    sculpt(g, p, V(0, 0, 0))",
    "    sculpt(g, p, V(0, 0, 0))\n    if sculpt is digitigrade_paw:\n"
    "        from ..beagle_paw import fit\n        fit(g, p)")
