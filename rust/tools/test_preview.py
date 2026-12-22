"""Check a packaged viewer and its CLI output without rendering the scene."""
import base64
from pathlib import Path
import sys

def main():
    template, model, preview = (Path(p).read_bytes() for p in sys.argv[1:])
    slot = b'<script id="asset" type="application/octet-stream"></script>'
    if template.count(slot) != 1:
        raise ValueError("Expected an empty viewer")
    embedded = slot.replace(b'</script>', base64.b64encode(model) + b'</script>')
    if preview != template.replace(slot, embedded):
        raise ValueError("Unexpected preview contents")

if __name__ == "__main__":
    main()
