"""Raster file inspector using GDAL Python bindings."""

from __future__ import annotations

import os
import re
import sys
from pathlib import Path
from typing import Any

# Ensure QGIS DLLs are findable on Windows
_QGIS_BIN = "D:/QGIS/bin"
if sys.platform == "win32" and os.path.isdir(_QGIS_BIN):
    os.environ["PATH"] = _QGIS_BIN + os.pathsep + os.environ.get("PATH", "")
    os.environ.setdefault("GDAL_DATA", "D:/QGIS/share/gdal")
    os.environ.setdefault("PROJ_DATA", "D:/QGIS/share/proj")


def _extract_variable_name(path: Path) -> str:
    """Extract variable name from filename (e.g. bio1.tif -> bio1)."""
    name = path.stem
    # Remove common suffixes
    for suffix in ["_current", "_present", "_1970_2000", "_baseline"]:
        if name.lower().endswith(suffix):
            name = name[: -len(suffix)]
    return name


def _extract_scenario(path: Path) -> str | None:
    """Try to extract scenario from path components."""
    parts = str(path).lower()
    for pattern in [
        r"ssp(\d+)-(\d+.\d+)",
        r"ssp(\d+.\d+)",
        r"rcp(\d+.\d+)",
        r"(current|present|baseline)",
    ]:
        m = re.search(pattern, parts)
        if m:
            return m.group(0)
    return None


def inspect_raster(path: Path) -> dict[str, Any]:
    """Inspect a raster file using GDAL."""
    try:
        from osgeo import gdal, osr
    except ImportError:
        return {
            "ok": False,
            "error": "GDAL Python bindings not available. Install with: pip install GDAL",
            "reviewCodes": [],
        }

    ds = gdal.Open(str(path), gdal.GA_ReadOnly)
    if ds is None:
        return {"ok": False, "error": f"GDAL cannot open: {path}", "reviewCodes": []}

    try:
        # Basic info
        driver = ds.GetDriver().ShortName
        width = ds.RasterXSize
        height = ds.RasterYSize
        band_count = ds.RasterCount

        # GeoTransform
        gt = ds.GetGeoTransform()
        if gt and len(gt) == 6:
            res_x = abs(gt[1])
            res_y = abs(gt[5])
            xmin = gt[0]
            ymax = gt[3]
            xmax = xmin + width * gt[1]
            ymin = ymax + height * gt[5]
        else:
            res_x = 0.0
            res_y = 0.0
            xmin = ymin = xmax = ymax = 0.0

        # CRS
        srs = osr.SpatialReference(wkt=ds.GetProjection())
        crs_str = None
        if srs.IsProjected():
            epsg = srs.GetAuthorityCode("PROJCS")
            if epsg:
                crs_str = f"EPSG:{epsg}"
            else:
                crs_str = srs.GetAttrValue("PROJCS")
        elif srs.IsGeographic():
            epsg = srs.GetAuthorityCode("GEOGCS")
            if epsg:
                crs_str = f"EPSG:{epsg}"
            else:
                crs_str = srs.GetAttrValue("GEOGCS")

        if not crs_str:
            crs_str = "UNKNOWN"

        # Data type from first band
        band = ds.GetRasterBand(1)
        data_type = gdal.GetDataTypeName(band.DataType) if band else "Unknown"
        nodata = band.GetNoDataValue() if band else None

        # Variable name and scenario
        variable_name = _extract_variable_name(path)
        scenario = _extract_scenario(path)

        metadata: dict[str, Any] = {
            "driver": driver,
            "variableName": variable_name,
            "scenario": scenario,
            "timeSlice": None,
            "crs": crs_str,
            "width": width,
            "height": height,
            "bandCount": band_count,
            "dataType": data_type,
            "xmin": round(xmin, 8),
            "ymin": round(ymin, 8),
            "xmax": round(xmax, 8),
            "ymax": round(ymax, 8),
            "resX": round(res_x, 10),
            "resY": round(res_y, 10),
            "noDataValue": nodata,
        }

        return {"ok": True, "metadata": {"raster": metadata}, "reviewCodes": []}

    finally:
        ds = None
