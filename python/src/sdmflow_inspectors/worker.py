"""sdmflow inspector worker.

Reads a JSON request from stdin (one line), inspects the file, and writes
a JSON response to stdout (one line).

Request:  {"operation": "inspect", "path": "<file path>"}
Response: {"ok": true, "metadata": {...}, "reviewCodes": [...]}
          {"ok": false, "error": "<message>"}
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import TextIO

from .csv_inspector import inspect_csv
from .raster_inspector import inspect_raster
from .vector_inspector import inspect_vector
from .maxent_inspector import inspect_maxent


def main(stdin: TextIO = sys.stdin, stdout: TextIO = sys.stdout) -> int:
    raw = stdin.readline()
    if not raw.strip():
        stdout.write(json.dumps({"ok": False, "error": "empty request"}) + "\n")
        return 1

    try:
        request = json.loads(raw)
    except json.JSONDecodeError as e:
        stdout.write(json.dumps({"ok": False, "error": f"invalid JSON: {e}"}) + "\n")
        return 1

    if not isinstance(request, dict):
        stdout.write(json.dumps({"ok": False, "error": "invalid request", "reviewCodes": []}) + "\n")
        return 1
    operation = request.get("operation")
    if operation != "inspect":
        stdout.write(
            json.dumps({"ok": False, "error": f"unknown operation: {operation}"}) + "\n"
        )
        return 1

    path_str = request.get("path")
    if not isinstance(path_str, str) or not path_str:
        stdout.write(json.dumps({"ok": False, "error": "missing path"}) + "\n")
        return 1

    path = Path(path_str)
    if not path.exists():
        stdout.write(json.dumps({"ok": False, "error": f"file not found: {path}"}) + "\n")
        return 1

    ext = path.suffix.lower()
    try:
        if ext in (".csv", ".tsv"):
            result = inspect_csv(path)
        elif ext in (".tif", ".tiff", ".asc", ".bil", ".hdr", ".adf", ".img", ".cog"):
            result = inspect_raster(path)
        elif ext in (".shp", ".gpkg", ".geojson", ".json", ".kml", ".kmz"):
            result = inspect_vector(path)
        elif ext == ".jar":
            result = inspect_maxent(path)
        else:
            result = {"ok": True, "metadata": None, "reviewCodes": []}
    except Exception as e:
        result = {"ok": False, "error": str(e)}

    stdout.write(json.dumps(result, ensure_ascii=True, separators=(",", ":")) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
