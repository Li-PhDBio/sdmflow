"""QGIS Processing Provider for sdmflow.

Registers sdmflow tools as QGIS Processing algorithms,
enabling batch execution and graphical modeler integration.

Usage in QGIS Python console:
    from sdmflow_inspectors.qgis_provider import register_provider
    register_provider()
"""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import Any


def _find_sdmflow() -> str:
    """Find the sdmflow binary."""
    # Check common locations
    candidates = [
        "sdmflow",
        str(Path(__file__).parent.parent.parent / "target" / "release" / "sdmflow.exe"),
        str(Path(__file__).parent.parent.parent / "target" / "release" / "sdmflow"),
    ]
    for c in candidates:
        if Path(c).exists():
            return c
    return "sdmflow"


def _run_sdmflow(args: list[str]) -> dict[str, Any]:
    """Run sdmflow command and return JSON output."""
    cmd = [_find_sdmflow()] + args
    try:
        result = subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            timeout=300,
        )
        if result.returncode != 0:
            return {"ok": False, "error": result.stderr.strip()}
        try:
            return json.loads(result.stdout)
        except json.JSONDecodeError:
            return {"ok": True, "output": result.stdout.strip()}
    except FileNotFoundError:
        return {"ok": False, "error": "sdmflow binary not found"}
    except subprocess.TimeoutExpired:
        return {"ok": False, "error": "Command timed out"}


def register_provider():
    """Register sdmflow as a QGIS Processing provider.

    Call this from QGIS Python console or plugin init.
    """
    try:
        from qgis.core import (
            QgsProcessingAlgorithm,
            QgsProcessingProvider,
            QgsProcessingParameterFile,
            QgsProcessingParameterFolderDestination,
            QgsProcessingParameterBoolean,
            QgsProcessingParameterNumber,
            QgsProcessingParameterString,
            QgsApplication,
        )
    except ImportError:
        print("QGIS not available. Cannot register provider.")
        return

    class SdmflowImportAlgorithm(QgsProcessingAlgorithm):
        """Import and scan data sources."""

        INPUT_PATHS = "INPUT_PATHS"
        OUTPUT_DIR = "OUTPUT_DIR"
        RECURSIVE = "RECURSIVE"

        def initAlgorithm(self, config=None):
            self.addParameter(
                QgsProcessingParameterFile(
                    self.INPUT_PATHS,
                    "Input paths (semicolon-separated)",
                    optional=False,
                )
            )
            self.addParameter(
                QgsProcessingParameterBoolean(
                    self.RECURSIVE,
                    "Recursive scan",
                    defaultValue=True,
                )
            )
            self.addParameter(
                QgsProcessingParameterFolderDestination(
                    self.OUTPUT_DIR,
                    "Output directory",
                    defaultValue="sdm_output",
                )
            )

        def processAlgorithm(self, parameters, context, feedback):
            paths = self.parameterAsString(parameters, self.INPUT_PATHS, context)
            recursive = self.parameterAsBool(parameters, self.RECURSIVE, context)
            output_dir = self.parameterAsString(parameters, self.OUTPUT_DIR, context)

            args = ["import", "--output", f"{output_dir}/manifest.yaml"]
            if recursive:
                args.append("--recursive")
            args.extend(paths.split(";"))

            feedback.pushInfo(f"Running: sdmflow {' '.join(args)}")
            result = _run_sdmflow(args)

            if not result.get("ok"):
                feedback.reportError(result.get("error", "Unknown error"))
                return {}

            feedback.pushInfo("Import complete")
            return {"OUTPUT": output_dir}

        def name(self):
            return "import"

        def displayName(self):
            return "Import Data Sources"

        def group(self):
            return "sdmflow"

        def groupId(self):
            return "sdmflow"

        def createInstance(self):
            return SdmflowImportAlgorithm()

    class SdmflowCleanAlgorithm(QgsProcessingAlgorithm):
        """Clean occurrence data."""

        INPUT_CSV = "INPUT_CSV"
        SPECIES = "SPECIES"
        THIN_KM = "THIN_KM"
        OUTPUT_DIR = "OUTPUT_DIR"

        def initAlgorithm(self, config=None):
            self.addParameter(
                QgsProcessingParameterFile(
                    self.INPUT_CSV,
                    "Occurrence CSV",
                    optional=False,
                )
            )
            self.addParameter(
                QgsProcessingParameterString(
                    self.SPECIES,
                    "Species name",
                    defaultValue="Unknown species",
                )
            )
            self.addParameter(
                QgsProcessingParameterNumber(
                    self.THIN_KM,
                    "Thinning distance (km)",
                    defaultValue=10.0,
                    optional=True,
                )
            )
            self.addParameter(
                QgsProcessingParameterFolderDestination(
                    self.OUTPUT_DIR,
                    "Output directory",
                    defaultValue="sdm_output",
                )
            )

        def processAlgorithm(self, parameters, context, feedback):
            csv_path = self.parameterAsString(parameters, self.INPUT_CSV, context)
            species = self.parameterAsString(parameters, self.SPECIES, context)
            thin_km = self.parameterAsDouble(parameters, self.THIN_KM, context)
            output_dir = self.parameterAsString(parameters, self.OUTPUT_DIR, context)

            args = [
                "clean", csv_path,
                "--species", species,
                "--output", f"{output_dir}/cleaned.csv",
                "--audit",
            ]
            if thin_km > 0:
                args.extend(["--thin-km", str(thin_km)])

            feedback.pushInfo(f"Running: sdmflow {' '.join(args)}")
            result = _run_sdmflow(args)

            if not result.get("ok"):
                feedback.reportError(result.get("error", "Unknown error"))
                return {}

            feedback.pushInfo("Cleaning complete")
            return {"OUTPUT": output_dir}

        def name(self):
            return "clean"

        def displayName(self):
            return "Clean Occurrences"

        def group(self):
            return "sdmflow"

        def groupId(self):
            return "sdmflow"

        def createInstance(self):
            return SdmflowCleanAlgorithm()

    class SdmflowDoctorAlgorithm(QgsProcessingAlgorithm):
        """Check environment and resources."""

        def initAlgorithm(self, config=None):
            pass

        def processAlgorithm(self, parameters, context, feedback):
            result = _run_sdmflow(["doctor", "--json"])

            if not result.get("ok"):
                feedback.reportError(result.get("error", "Unknown error"))
                return {}

            feedback.pushInfo(json.dumps(result, indent=2))
            return {}

        def name(self):
            return "doctor"

        def displayName(self):
            return "Environment Check"

        def group(self):
            return "sdmflow"

        def groupId(self):
            return "sdmflow"

        def createInstance(self):
            return SdmflowDoctorAlgorithm()

    # Register provider
    class SdmflowProvider(QgsProcessingProvider):
        def loadAlgorithms(self):
            self.addAlgorithm(SdmflowImportAlgorithm())
            self.addAlgorithm(SdmflowCleanAlgorithm())
            self.addAlgorithm(SdmflowDoctorAlgorithm())

        def id(self):
            return "sdmflow"

        def name(self):
            return "sdmflow"

        def longName(self):
            return "Species Distribution Modeling Workflow"

    provider = SdmflowProvider()
    QgsApplication.processingRegistry().addProvider(provider)
    print("sdmflow Processing provider registered.")
    return provider


if __name__ == "__main__":
    print("sdmflow QGIS Processing Provider")
    print("Usage: from sdmflow_inspectors.qgis_provider import register_provider; register_provider()")
