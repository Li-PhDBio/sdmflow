"""MAXENT JAR file inspector."""

from __future__ import annotations

import zipfile
from pathlib import Path
from typing import Any


def inspect_maxent(path: Path) -> dict[str, Any]:
    """Inspect a MAXENT JAR file to extract version and main class."""
    main_class = "density.MaxEnt"
    jar_version = None
    min_java = 8

    try:
        with zipfile.ZipFile(path, "r") as zf:
            # Try to read MANIFEST.MF for version
            try:
                manifest = zf.read("META-INF/MANIFEST.MF").decode("utf-8")
                for line in manifest.splitlines():
                    if line.startswith("Implementation-Version:") or line.startswith(
                        "Specification-Version:"
                    ):
                        jar_version = line.split(":", 1)[1].strip()
                        break
            except (KeyError, UnicodeDecodeError):
                pass

            # Check for main class
            try:
                zf.getinfo("density/MaxEnt.class")
            except KeyError:
                # Try alternative locations
                for name in zf.namelist():
                    if "maxent" in name.lower() and name.endswith(".class"):
                        main_class = name.replace("/", ".").removesuffix(".class")
                        break

    except zipfile.BadZipFile:
        return {"ok": False, "error": "Not a valid JAR file", "reviewCodes": []}

    metadata = {
        "jarVersion": jar_version,
        "mainClass": main_class,
        "minimumJavaMajorVersion": min_java,
        "distribution": "LOCAL_REGISTERED",
    }

    review_codes = ["W-DATA-MAXENT-LOCAL-JAR"]

    return {"ok": True, "metadata": {"maxent": metadata}, "reviewCodes": review_codes}
