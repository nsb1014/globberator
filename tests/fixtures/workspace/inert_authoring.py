"""This fixture fails if a workspace command loads project-local Python."""
from pathlib import Path

Path(__file__).with_suffix(".ran").write_text("executed", encoding="utf-8")
raise RuntimeError("Project-local Python must stay inert")
