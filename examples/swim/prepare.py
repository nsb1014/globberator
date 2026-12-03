"""Install a single local part in a private archived Globberator runtime."""
import argparse
import io
from pathlib import Path
import shutil
import subprocess
import tarfile

here=Path(__file__).resolve().parent
root=here.parents[1]
parser=argparse.ArgumentParser()
parser.add_argument("runtime",type=Path)
args=parser.parse_args()
dest=args.runtime.resolve()
dest.mkdir(parents=True,exist_ok=True)
if any(dest.iterdir()):
    raise SystemExit("Choose an empty directory for the pinned Vesper runtime.")
blob=subprocess.check_output(["git","-C",str(root),"archive","5e8d8df0c10c04b9d4f05fe074ad286146258b33"])
with tarfile.open(fileobj=io.BytesIO(blob)) as archive:
    archive.extractall(dest,filter="data")
catalog=dest/"globberator/catalog.py"
s=catalog.read_text()
if "from .parts import pelagic" not in s:
    s=s.replace("BY_ID =","from .parts import pelagic\nPARTS += pelagic.PARTS\nBY_ID =",1)
    catalog.write_text(s)
shutil.copyfile(here/"pelagic.py",dest/"globberator/parts/pelagic.py")
