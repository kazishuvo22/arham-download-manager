#!/usr/bin/env python3
"""Deterministic cross-platform packager for the Manifest V3 browser extension."""

from __future__ import annotations

import hashlib
import json
import sys
import zipfile
from pathlib import Path

FIXED_ZIP_TIME = (2026, 1, 1, 0, 0, 0)
REGULAR_FILE_ATTR = 0o100644 << 16


def build_archive(ext_dir: Path, out_path: Path) -> tuple[int, str]:
    files = sorted(
        (p for p in ext_dir.rglob("*") if p.is_file()),
        key=lambda p: p.relative_to(ext_dir).as_posix(),
    )
    out_path.parent.mkdir(parents=True, exist_ok=True)
    if out_path.exists():
        out_path.unlink()

    with zipfile.ZipFile(out_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for file_path in files:
            rel = file_path.relative_to(ext_dir).as_posix()
            info = zipfile.ZipInfo(filename=rel, date_time=FIXED_ZIP_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = REGULAR_FILE_ATTR
            zf.writestr(info, file_path.read_bytes())

    raw = out_path.read_bytes()
    return len(raw), hashlib.sha256(raw).hexdigest()


def main() -> int:
    repo_root = Path(__file__).resolve().parents[2]
    ext_dir = repo_root / "browser-extension"
    manifest_path = ext_dir / "manifest.json"
    if not manifest_path.is_file():
        print(f"Missing manifest: {manifest_path}", file=sys.stderr)
        return 1

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    version = manifest.get("version", "0.1.0")
    out_dir = repo_root / "dist"

    targets = [
        out_dir / f"arham-download-manager-{version}-extension-chromium.zip",
        out_dir / f"arham-download-manager-{version}-extension-firefox.xpi",
    ]
    for target in targets:
        size, digest = build_archive(ext_dir, target)
        print(f"Packaged: {target.relative_to(repo_root)} ({size} bytes) sha256={digest}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
