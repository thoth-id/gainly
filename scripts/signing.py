#!/usr/bin/env python3
"""Print one value from signing.local.toml (ADR-0037).

Usage: python3 scripts/signing.py <key>
"""

import sys
import tomllib
from pathlib import Path

PATH = Path(__file__).resolve().parent.parent / "signing.local.toml"


def main() -> int:
    key = sys.argv[1]
    if not PATH.exists():
        print(f"{PATH.name} not found: copy signing.example.toml to it and fill it in", file=sys.stderr)
        return 1
    with open(PATH, "rb") as f:
        values = tomllib.load(f)
    if not values.get(key):
        print(f"{key} is missing in {PATH.name}", file=sys.stderr)
        return 1
    print(values[key])
    return 0


if __name__ == "__main__":
    sys.exit(main())
