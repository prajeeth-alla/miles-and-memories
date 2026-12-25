#!/usr/bin/env bash
# Writes dist/build-info.json: what the files in dist were built from.
#
#   scripts/build-info.sh debug|release
set -euo pipefail
cd "$(dirname "$0")/.."

python3 - "$1" <<'PY'
import hashlib, json, os, re, subprocess, sys
from datetime import datetime, timezone
from pathlib import Path

def git(*arguments):
    return subprocess.run(["git", *arguments], capture_output=True, text=True).stdout.strip()

env = os.environ.get
files = [f for f in sorted(Path("dist").glob(f"*-{sys.argv[1]}*")) if f.suffix in (".apk", ".aab")]
info = {
    "version": env("MM_VERSION") or re.search(r'^version = "(.*)"', Path("Cargo.toml").read_text(), re.M)[1],
    "build_type": sys.argv[1],
    "build_number": env("MM_BUILD_NUMBER"),
    "commit": env("GITHUB_SHA") or git("rev-parse", "HEAD"),
    "branch": env("GITHUB_HEAD_REF") or env("GITHUB_REF_NAME") or git("branch", "--show-current"),
    "built_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
    "files": {f.name: {"bytes": f.stat().st_size, "sha256": hashlib.sha256(f.read_bytes()).hexdigest()} for f in files},
}
Path("dist/build-info.json").write_text(json.dumps(info, indent=2) + "\n")
print(json.dumps(info, indent=2))
PY
