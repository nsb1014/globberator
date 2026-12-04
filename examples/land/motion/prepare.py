"""Fit Beagle standing height and observed lateral-sequence walk in a private runtime."""
from pathlib import Path
import sys

module = Path(sys.argv[1]) / "globberator" / "animator.py"
source = module.read_text()
changes = {
    "0.0 if self.humanoid else self.walk_settle, gait":
        '0.0 if self.humanoid or self.clip == "idle" else self.walk_settle, gait',
    "(0.25 if gi == 1 else 0.0)": "(0.84 if gi == 1 else 0.0)",
    "0.75 if n == 4 else 0.65": "0.60 if n == 4 else 0.65",
}
source = source.replace("(0.80 if gi == 1 else 0.0)", "(0.84 if gi == 1 else 0.0)")
for old, new in changes.items():
    if old in source:
        assert source.count(old) == 1
        source = source.replace(old, new)
    elif new not in source:
        raise ValueError(f"Unrecognized framework version at {old}")
# The native quadruped already raises and lowers its body through support.
# Give the short stance a small lateral transfer toward the loaded side.
anchor = "            pace = .05 * clamp(self.speed"
addition = (
    '            if len(legs) == 4 and self.clip == "walk":\n'
    '                shift = .009 * self.leg_len * lateral * min(moving, 1.)\n'
    '                off.x += shift\n'
    '                roll += .45 * shift / max(self.leg_len, 1e-6)\n'
)
if addition not in source:
    assert source.count(anchor) == 1
    source = source.replace(anchor, addition + anchor)
module.write_text(source)
