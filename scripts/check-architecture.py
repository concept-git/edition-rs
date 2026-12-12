"""Check crate boundaries from Cargo metadata, without fetching dependencies."""
import json
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parents[1]
metadata = json.loads(subprocess.check_output(
    ["rtk", "proxy", "cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=root
))
packages = {p["name"]: p for p in metadata["packages"]}
modules = {
    "identity": "generic", "access": "generic", "audit": "supporting",
    "authoring": "core", "release": "core", "delivery": "core",
}
for module in modules:
    for layer in ("domain", "app", "io"):
        name = f"{module}-{layer}"
        expected = root / "crates" / module / layer / "Cargo.toml"
        assert Path(packages[name]["manifest_path"]) == expected, name
for name, package in packages.items():
    for dependency in package["dependencies"]:
        if dependency["kind"] == "dev" or dependency["name"] not in packages:
            continue
        target = dependency["name"]
        if name.endswith("-domain"):
            assert target.endswith("-domain"), f"Domain depends on outer layer: {name} -> {target}"
        if name.endswith("-app"):
            assert not target.endswith("-io") and target != "server", f"Application depends on adapter: {name} -> {target}"
        if name in ("db", "outbox", "log"):
            assert target in ("db", "outbox", "log"), f"Platform depends on business: {name} -> {target}"
print("Architecture boundaries verified: 18 business crates, 3 platform crates, server.")
