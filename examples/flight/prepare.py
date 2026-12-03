"""Install only the original wing family in a clean archived build runtime."""
from pathlib import Path
import shutil,sys
runtime=Path(sys.argv[1]).resolve()
here=Path(__file__).resolve().parent
target=runtime/"globberator"
shutil.copy2(here/"wing.py",target/"samara_wing.py")
catalog=target/"catalog.py"
source=catalog.read_text()
if "from .samara_wing" not in source:
    anchor="BY_ID = {**LEGACY"
    assert source.count(anchor)==1
    source=source.replace(anchor,"from .samara_wing import PART as SAMARA_WING, MANTLE, TERGITE\nPARTS.extend((SAMARA_WING,MANTLE,TERGITE))\n"+anchor)
    catalog.write_text(source)
