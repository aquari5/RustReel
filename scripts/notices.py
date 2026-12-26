"""Generate Windows dependency notices from the exact archives in Cargo.lock."""
from collections import defaultdict
from pathlib import Path
import hashlib
import os
import tarfile
import tomllib

root = Path(__file__).resolve().parents[1]
registry = Path(os.environ.get("CARGO_HOME", root / ".local/cargo")) / "registry/cache"
notices = defaultdict(list)
entries = tomllib.loads((root / "windows/Cargo.lock").read_text(encoding="utf-8"))["package"]
for entry in entries:
    if "source" not in entry:
        continue
    name = entry["name"] + "-" + entry["version"]
    archive = next(registry.glob("*/" + name + ".crate"), None)
    if not archive or hashlib.sha256(archive.read_bytes()).hexdigest() != entry["checksum"]:
        raise RuntimeError(f"Missing or invalid archive for {name}. Run cargo fetch --locked first.")
    with tarfile.open(archive, "r:gz") as crate:
        documents = [
            p for p in crate if p.isfile() and p.name.count("/") == 1
            and p.name.rsplit("/", 1)[1].lower() in {"license-mit", "license", "licence", "license-unicode"}
        ]
        if not documents:
            raise RuntimeError(f"Check license for {name}")
        for doc in documents:
            notices[crate.extractfile(doc).read().decode("utf-8").strip()].append(name)

dest = root / "dist/Windows/THIRD-PARTY.txt"
dest.parent.mkdir(parents=True, exist_ok=True)
with dest.open("w", encoding="utf-8", newline="\n") as f:
    print("RustReel · Rust dependencies of the Windows build", file=f)
    for license_text, names in notices.items():
        print("\n" + "=" * 70 + "\n" + "\n".join(sorted(names)) + "\n\n" + license_text, file=f)
