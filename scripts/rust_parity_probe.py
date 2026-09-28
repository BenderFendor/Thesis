#!/usr/bin/env python3
"""Call every safe read route on FastAPI and the Rust server and compare the results.

Both servers must share one database. The probe walks `backend/openapi.json`, calls each
GET operation that needs no path parameter and no required query parameter, and reports
per-operation whether status codes and JSON shapes agree. It writes nothing.

    uv run scripts/rust_parity_probe.py --python http://127.0.0.1:8122 --rust http://127.0.0.1:8121
"""

from __future__ import annotations

import argparse
import json
import sys
import urllib.error
import urllib.request
from collections import Counter
from pathlib import Path
from typing import Any

OPENAPI = Path(__file__).resolve().parents[1] / "backend" / "openapi.json"
SKIP_PREFIXES = ("/docs", "/redoc", "/openapi.json", "/ws")
STREAM_MARKERS = ("stream", "events")


def fetch(base: str, path: str, timeout: float) -> tuple[int, Any]:
    """Return (status, parsed JSON or text). Network failures map to status 0."""
    request = urllib.request.Request(base + path, headers={"accept": "application/json"})
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            status, body = response.status, response.read()
    except urllib.error.HTTPError as error:
        status, body = error.code, error.read()
    except (urllib.error.URLError, TimeoutError, OSError):
        return 0, None
    try:
        return status, json.loads(body)
    except ValueError:
        return status, body[:80].decode("utf-8", "replace")


def shape(value: Any, depth: int = 0) -> Any:
    """Type skeleton of a JSON value: dict keys and element types, not values."""
    if isinstance(value, dict):
        return {key: shape(item, depth + 1) for key, item in sorted(value.items())} if depth < 4 else "object"
    if isinstance(value, list):
        return [shape(value[0], depth + 1)] if value else []
    return type(value).__name__


def readable_operations(spec: dict[str, Any]) -> list[str]:
    paths = []
    for path, item in sorted(spec["paths"].items()):
        operation = item.get("get")
        if operation is None or "{" in path or path.startswith(SKIP_PREFIXES):
            continue
        if any(marker in path for marker in STREAM_MARKERS):
            continue
        required = [p for p in operation.get("parameters", []) if p.get("required")]
        if required:
            continue
        paths.append(path)
    return paths


def classify(python: tuple[int, Any], rust: tuple[int, Any]) -> str:
    if rust[0] == 0:
        return "rust_unreachable"
    if python[0] != rust[0]:
        return "rust_missing" if rust[0] == 404 and python[0] != 404 else "status_differs"
    if python[1] == rust[1]:
        return "identical"
    return "same_shape" if shape(python[1]) == shape(rust[1]) else "shape_differs"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--python", required=True, help="FastAPI base URL")
    parser.add_argument("--rust", required=True, help="Rust server base URL")
    parser.add_argument("--timeout", type=float, default=20.0)
    parser.add_argument("--show", default="rust_missing,status_differs,shape_differs,rust_unreachable")
    args = parser.parse_args()

    spec = json.loads(OPENAPI.read_text())
    counts: Counter[str] = Counter()
    shown = set(args.show.split(","))
    for path in readable_operations(spec):
        python, rust = fetch(args.python, path, args.timeout), fetch(args.rust, path, args.timeout)
        verdict = classify(python, rust)
        counts[verdict] += 1
        if verdict in shown:
            print(f"{verdict:16} {path}  python={python[0]} rust={rust[0]}")
    print("\n" + ", ".join(f"{name}={count}" for name, count in sorted(counts.items())))
    bad = sum(counts[name] for name in ("rust_missing", "status_differs", "shape_differs", "rust_unreachable"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
