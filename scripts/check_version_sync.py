#!/usr/bin/env python3
"""Validate 5-manifest SemVer synchronization and optional GitHub tag alignment."""

import argparse
import json
import os
import pathlib
import re
import sys

SEMVER_3_RE = re.compile(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$")


def read_versions(root: pathlib.Path) -> dict[str, str]:
    cargo_text = (root / "Cargo.toml").read_text(encoding="utf-8")
    cargo_m = re.search(r'^version\s*=\s*"([^"]+)"', cargo_text, re.M)
    cargo_ver = cargo_m.group(1) if cargo_m else ""

    root_pkg = json.loads((root / "package.json").read_text(encoding="utf-8")).get("version", "")
    desk_pkg = json.loads((root / "apps/desktop/package.json").read_text(encoding="utf-8")).get("version", "")
    tauri_ver = json.loads(
        (root / "apps/desktop/src-tauri/tauri.conf.json").read_text(encoding="utf-8")
    ).get("version", "")

    api_text = (root / "apps/desktop/src/lib/api.ts").read_text(encoding="utf-8")
    api_m = re.search(r"APP_VERSION\s*=\s*'([^']+)'", api_text)
    api_ver = api_m.group(1) if api_m else ""

    return {
        "Cargo.toml": cargo_ver,
        "package.json": root_pkg,
        "apps/desktop/package.json": desk_pkg,
        "apps/desktop/src-tauri/tauri.conf.json": tauri_ver,
        "apps/desktop/src/lib/api.ts": api_ver,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify KanalCast 5-file version sync.")
    parser.add_argument(
        "--write-github-output",
        action="store_true",
        help="Write resolved release tag= to GITHUB_OUTPUT.",
    )
    args = parser.parse_args()

    root = pathlib.Path(__file__).resolve().parent.parent
    versions = read_versions(root)
    unique = set(versions.values())
    if len(unique) != 1 or not next(iter(unique)):
        print(f"ERROR: Version manifest mismatch across repo: {versions}", file=sys.stderr)
        return 1

    version = next(iter(unique))
    if not SEMVER_3_RE.match(version):
        print(
            f"ERROR: Version {version!r} violates 3-segment SemVer (MAJOR.MINOR.PATCH, no leading zeros).",
            file=sys.stderr,
        )
        return 1

    ref = os.environ.get("GITHUB_REF", "")
    ref_name = os.environ.get("GITHUB_REF_NAME", "")
    if ref.startswith("refs/tags/v"):
        expected = f"v{version}"
        if ref_name != expected:
            print(
                f"ERROR: Git tag {ref_name!r} does not match manifest version {expected!r}",
                file=sys.stderr,
            )
            return 1
        tag = ref_name
    else:
        run_num = os.environ.get("GITHUB_RUN_NUMBER", "0")
        tag = f"v{version}-build.{run_num}"

    if args.write_github_output:
        gh_out = os.environ.get("GITHUB_OUTPUT")
        if not gh_out:
            print("ERROR: GITHUB_OUTPUT is not set.", file=sys.stderr)
            return 1
        with open(gh_out, "a", encoding="utf-8") as fh:
            fh.write(f"tag={tag}\n")
        print(f"Validated release tag: {tag}")
    else:
        print(f"Verified 5-manifest SemVer sync: {version}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
