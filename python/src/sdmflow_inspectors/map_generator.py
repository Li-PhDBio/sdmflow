"""QGIS-based map generator for sdmflow export.

Reads a JSON request from stdin, generates maps using QGIS, writes response to stdout.

Request:
{
  "operation": "generate_maps",
  "output_dir": "<path>",
  "occurrence_csv": "<path>",
  "study_area_extent": {"xmin": -180, "ymin": -90, "xmax": 180, "ymax": 90},
  "cv_blocks_geojson": "<path>",
  "background_csv": "<path>",
  "maps": ["global_points", "global_points_m", "cv_blocks", "per_block"]
}

Response:
{"ok": true, "maps": ["<path1>", "<path2>", ...]}
{"ok": false, "error": "<message>"}
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path
from typing import Any, TextIO

# QGIS environment setup
_QGIS_PREFIX = "D:/QGIS/apps/qgis"
_QGIS_BIN = "D:/QGIS/bin"

if sys.platform == "win32":
    os.environ["PATH"] = _QGIS_BIN + os.pathsep + os.environ.get("PATH", "")
    os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
    os.environ.setdefault("QT_PLUGIN_PATH", f"{_QGIS_PREFIX}/plugins")


def _init_qgis():
    """Initialize QGIS application."""
    try:
        from qgis.core import (
            QColor,
            QgsApplication,
            QgsCoordinateReferenceSystem,
            QgsProject,
            QgsRectangle,
            QgsVectorLayer,
            QgsRasterLayer,
            QgsSymbol,
            QgsSingleSymbolRenderer,
            QgsRendererCategory,
            QgsCategorizedSymbolRenderer,
            QgsPalLayerSettings,
            QgsVectorLayerSimpleLabeling,
            QgsLayoutExporter,
            QgsLayoutItemMap,
            QgsLayoutItemLabel,
            QgsLayoutPoint,
            QgsPrintLayout,
        )

        qgs = QgsApplication([], False)
        qgs.setPrefixPath(_QGIS_PREFIX, False)
        qgs.initQgis()
        return qgs, {
            "QColor": QColor,
            "QgsApplication": QgsApplication,
            "QgsCoordinateReferenceSystem": QgsCoordinateReferenceSystem,
            "QgsProject": QgsProject,
            "QgsPrintLayout": QgsPrintLayout,
            "QgsRectangle": QgsRectangle,
            "QgsVectorLayer": QgsVectorLayer,
            "QgsRasterLayer": QgsRasterLayer,
            "QgsSymbol": QgsSymbol,
            "QgsSingleSymbolRenderer": QgsSingleSymbolRenderer,
            "QgsRendererCategory": QgsRendererCategory,
            "QgsCategorizedSymbolRenderer": QgsCategorizedSymbolRenderer,
            "QgsPalLayerSettings": QgsPalLayerSettings,
            "QgsVectorLayerSimpleLabeling": QgsVectorLayerSimpleLabeling,
            "QgsLayoutExporter": QgsLayoutExporter,
            "QgsLayoutItemMap": QgsLayoutItemMap,
            "QgsLayoutItemLabel": QgsLayoutItemLabel,
            "QgsLayoutPoint": QgsLayoutPoint,
        }
    except ImportError as e:
        return None, str(e)


def _create_occurrence_layer(csv_path: str, qgis_modules: dict) -> Any:
    """Create a point layer from occurrence CSV."""
    QgsVectorLayer = qgis_modules["QgsVectorLayer"]
    layer = QgsVectorLayer(
        f"{csv_path}?delimiter=,&xField=longitude&yField=latitude&crs=EPSG:4326",
        "occurrences",
        "delimitedtext",
    )
    if not layer.isValid():
        # Try with semicolon
        layer = QgsVectorLayer(
            f"{csv_path}?delimiter=;&xField=longitude&yField=latitude&crs=EPSG:4326",
            "occurrences",
            "delimitedtext",
        )
    return layer if layer.isValid() else None


def _create_blocks_layer(geojson_path: str, qgis_modules: dict) -> Any:
    """Create a polygon layer from CV blocks GeoJSON."""
    QgsVectorLayer = qgis_modules["QgsVectorLayer"]
    layer = QgsVectorLayer(geojson_path, "cv_blocks", "ogr")
    return layer if layer.isValid() else None


def _create_background_layer(csv_path: str, qgis_modules: dict) -> Any:
    """Create a point layer from background CSV."""
    QgsVectorLayer = qgis_modules["QgsVectorLayer"]
    layer = QgsVectorLayer(
        f"{csv_path}?delimiter=,&xField=longitude&yField=latitude&crs=EPSG:4326",
        "background",
        "delimitedtext",
    )
    return layer if layer.isValid() else None


def _setup_world_crs(qgis_modules: dict) -> Any:
    """Get EPSG:4326 CRS."""
    QgsCoordinateReferenceSystem = qgis_modules["QgsCoordinateReferenceSystem"]
    return QgsCoordinateReferenceSystem("EPSG:4326")


def _export_map(
    project: Any,
    qgis_modules: dict,
    output_path: str,
    fmt: str = "tif",
    dpi: int = 300,
) -> bool:
    """Export current map canvas to TIFF or PDF."""
    QgsLayoutExporter = qgis_modules["QgsLayoutExporter"]
    QgsPrintLayout = qgis_modules["QgsPrintLayout"]
    QgsLayoutItemMap = qgis_modules["QgsLayoutItemMap"]
    QgsLayoutPoint = qgis_modules["QgsLayoutPoint"]

    # Create a print layout
    layout_name = Path(output_path).stem

    layout = QgsPrintLayout(project)
    layout.initializeDefaults()
    layout.setName(layout_name)

    # Add map item
    map_item = QgsLayoutItemMap(layout)
    map_item.setRect(20, 20, 500, 300)
    map_item.setExtent(project.instance().extent())
    layout.addLayoutItem(map_item)

    # Add title
    QgsLayoutItemLabel = qgis_modules["QgsLayoutItemLabel"]
    title = QgsLayoutItemLabel(layout)
    title.setText(layout_name.replace("_", " "))
    title.setFontSize(14)
    title.setPos(QgsLayoutPoint(20, 5, qgis_modules["QgsUnitTypes"].LayoutMillimeters))
    layout.addLayoutItem(title)

    # Export
    exporter = QgsLayoutExporter(layout)

    if fmt == "tif":
        settings = QgsLayoutExporter.ImageExportSettings()
        settings.dpi = dpi
        settings.imageSize = (2480, 3508)  # A4 at 300dpi
        result = exporter.exportToImage(output_path, settings)
    elif fmt == "pdf":
        settings = QgsLayoutExporter.PdfExportSettings()
        settings.dpi = dpi
        result = exporter.exportToPdf(output_path, settings)
    else:
        return False

    return result == QgsLayoutExporter.Success


def generate_maps(request: dict) -> dict:
    """Generate all requested maps."""
    output_dir = Path(request["output_dir"])
    maps_dir = output_dir / "maps"
    maps_dir.mkdir(parents=True, exist_ok=True)

    qgs, qgis = _init_qgis()
    if qgs is None:
        return {"ok": False, "error": f"QGIS init failed: {qgis}"}

    try:
        from qgis.core import QgsProject, QgsRectangle

        project = QgsProject.instance()
        crs = _setup_world_crs(qgis)
        generated = []

        occurrence_csv = request.get("occurrence_csv")
        blocks_geojson = request.get("cv_blocks_geojson")
        background_csv = request.get("background_csv")
        extent = request.get("study_area_extent", {})
        maps_to_gen = request.get("maps", [])

        # Load occurrence layer
        occ_layer = None
        if occurrence_csv and Path(occurrence_csv).exists():
            occ_layer = _create_occurrence_layer(occurrence_csv, qgis)

        # Load blocks layer
        blocks_layer = None
        if blocks_geojson and Path(blocks_geojson).exists():
            blocks_layer = _create_blocks_layer(blocks_geojson, qgis)

        # Load background layer
        bg_layer = None
        if background_csv and Path(background_csv).exists():
            bg_layer = _create_background_layer(background_csv, qgis)

        # Set project CRS
        project.setCrs(crs)

        # Map 1: Global points
        if "global_points" in maps_to_gen and occ_layer:
            project.removeAllMapLayers()
            occ_layer.setName("Filtered Occurrences")
            # Style: red dots
            symbol = qgis["QgsSymbol"].defaultSymbol(occ_layer.geometryType())
            symbol.setColor(qgis["QColor"](255, 0, 0))
            symbol.setSize(2)
            occ_layer.setRenderer(qgis["QgsSingleSymbolRenderer"](symbol))
            project.addMapLayer(occ_layer)

            if extent:
                rect = QgsRectangle(
                    extent.get("xmin", -180), extent.get("ymin", -90),
                    extent.get("xmax", 180), extent.get("ymax", 90),
                )
                project.instance().setExtent(rect)

            out_path = str(maps_dir / "global_points.tif")
            if _export_map(project, qgis, out_path, "tif"):
                generated.append(out_path)
            out_pdf = str(maps_dir / "global_points.pdf")
            _export_map(project, qgis, out_pdf, "pdf")

        # Map 2: Global points + M boundary
        if "global_points_m" in maps_to_gen and occ_layer:
            project.removeAllMapLayers()
            project.addMapLayer(occ_layer.clone())
            # TODO: add M boundary polygon if provided
            out_path = str(maps_dir / "global_points_m.tif")
            if _export_map(project, qgis, out_path, "tif"):
                generated.append(out_path)
            out_pdf = str(maps_dir / "global_points_m.pdf")
            _export_map(project, qgis, out_pdf, "pdf")

        # Map 3: CV blocks
        if "cv_blocks" in maps_to_gen and blocks_layer:
            project.removeAllMapLayers()
            blocks_layer.setName("CV Blocks")
            # Style: categorized by fold_id
            project.addMapLayer(blocks_layer)
            out_path = str(maps_dir / "cv_blocks.tif")
            if _export_map(project, qgis, out_path, "tif"):
                generated.append(out_path)
            out_pdf = str(maps_dir / "cv_blocks.pdf")
            _export_map(project, qgis, out_pdf, "pdf")

        # Map 4: Per-block maps
        if "per_block" in maps_to_gen and blocks_layer and bg_layer and occ_layer:
            # Get unique block IDs
            block_ids = set()
            for feat in blocks_layer.getFeatures():
                bid = feat.attribute("block_id")
                if bid is not None:
                    block_ids.add(bid)

            for bid in sorted(block_ids):
                project.removeAllMapLayers()
                block_name = f"block_{bid}"

                # Filter blocks to this block
                blocks_layer.setSubsetString(f"block_id = {bid}")
                project.addMapLayer(blocks_layer.clone())

                # Filter background to this block (by spatial intersection)
                bg_layer.setSubsetString(f"block_id = {bid}")
                project.addMapLayer(bg_layer.clone())

                # Add occurrence points
                project.addMapLayer(occ_layer.clone())

                out_path = str(maps_dir / f"{block_name}_bg.tif")
                if _export_map(project, qgis, out_path, "tif"):
                    generated.append(out_path)
                out_pdf = str(maps_dir / f"{block_name}_bg.pdf")
                _export_map(project, qgis, out_pdf, "pdf")

                # Reset filters
                blocks_layer.setSubsetString("")
                bg_layer.setSubsetString("")

        return {"ok": True, "maps": generated}

    except Exception as e:
        return {"ok": False, "error": str(e)}
    finally:
        qgs.exitQgis()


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

    operation = request.get("operation")
    if operation == "generate_maps":
        result = generate_maps(request)
    elif operation == "health_check":
        result = {"ok": True, "message": "map_generator ready"}
    else:
        result = {"ok": False, "error": f"unknown operation: {operation}"}

    stdout.write(json.dumps(result, ensure_ascii=True, separators=(",", ":")) + "\n")
    return 0 if result.get("ok") else 1


if __name__ == "__main__":
    raise SystemExit(main())
