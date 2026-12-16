"""Only package explicitly listed public source files. Never glob credentials."""
import json
from pathlib import Path

root = Path(__file__).resolve().parent.parent
packages = {
    "homekit": ("1.0.0", "integrations/homekit", [
        "addon.json", "accessories.js", "bridge.js", "package.json", "package-lock.json", "README.md"
    ]),
    "uptime": ("1.0.0", "marketplace/uptime", ["addon.json", "uptime.py"]),
}
catalog = {
    key: {"version": version, "files": {
        name: (root / folder / name).read_text(encoding="utf-8") for name in files
    }} for key, (version, folder, files) in packages.items()
}
(root / "marketplace/catalog.json").write_text(json.dumps(catalog, indent=2) + "\n")
