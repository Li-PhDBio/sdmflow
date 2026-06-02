"""Vector file inspector using pyogrio / geopandas."""

from __future__ import annotations

from pathlib import Path
from typing import Any


def inspect_vector(path: Path) -> dict[str, Any]:
    """Inspect a vector file and extract metadata."""
    try:
        import pyogrio
    except ImportError:
        return {"ok": False, "error": "pyogrio not available", "reviewCodes": []}

    try:
        info = pyogrio.read_info(str(path))
    except Exception as e:
        return {"ok": False, "error": f"Cannot read vector: {e}", "reviewCodes": []}

    driver = info.get("driver", "UNKNOWN")
    crs_str = None
    crs_info = info.get("crs")
    if crs_info:
        # pyogrio returns CRS as WKT or authority string
        try:
            from pyproj import CRS

            crs_obj = CRS.from_user_input(crs_info)
            epsg = crs_obj.to_epsg()
            if epsg:
                crs_str = f"EPSG:{epsg}"
            else:
                crs_str = crs_obj.srs
        except Exception:
            crs_str = str(crs_info)

    if not crs_str:
        crs_str = "UNKNOWN"

    feature_count = info.get("features", 0)
    geometry_types = info.get("geometry_type", [])
    if isinstance(geometry_types, str):
        geometry_types = [geometry_types]
    # Normalize geometry types
    normalized = []
    for gt in geometry_types:
        gt_upper = gt.upper() if gt else "UNKNOWN"
        if "POINT" in gt_upper and "MULTI" not in gt_upper:
            normalized.append("POINT")
        elif "MULTIPOINT" in gt_upper:
            normalized.append("MULTIPOINT")
        elif "LINE" in gt_upper and "MULTI" not in gt_upper:
            normalized.append("LINESTRING")
        elif "MULTILINE" in gt_upper:
            normalized.append("MULTILINESTRING")
        elif "POLYGON" in gt_upper and "MULTI" not in gt_upper:
            normalized.append("POLYGON")
        elif "MULTIPOLYGON" in gt_upper:
            normalized.append("MULTIPOLYGON")
        elif "COLLECTION" in gt_upper:
            normalized.append("GEOMETRYCOLLECTION")
        else:
            normalized.append("UNKNOWN")

    # Get extent from bounds
    bounds = info.get("bounds")
    if bounds and len(bounds) == 4:
        xmin, ymin, xmax, ymax = [float(b) for b in bounds]
    else:
        xmin = ymin = xmax = ymax = 0.0

    metadata = {
        "driver": driver,
        "crs": crs_str,
        "geometryTypes": normalized if normalized else ["UNKNOWN"],
        "featureCount": feature_count,
        "xmin": round(xmin, 8),
        "ymin": round(ymin, 8),
        "xmax": round(xmax, 8),
        "ymax": round(ymax, 8),
    }

    return {"ok": True, "metadata": {"vector": metadata}, "reviewCodes": []}
