"""Tests for sdmflow inspectors."""

from __future__ import annotations

import csv
import json
import tempfile
from io import StringIO
from pathlib import Path

import pytest


# -- CSV inspector tests --


def test_inspect_csv_basic():
    from sdmflow_inspectors.csv_inspector import inspect_csv

    with tempfile.NamedTemporaryFile(mode="w", suffix=".csv", delete=False, newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["species", "longitude", "latitude", "observed_at"])
        writer.writerow(["Tuta absoluta", -73.2, 4.5, "2020-01-01"])
        writer.writerow(["Tuta absoluta", -74.1, 5.1, "2020-02-15"])
        path = Path(f.name)

    result = inspect_csv(path)
    assert result["ok"] is True

    meta = result["metadata"]["occurrence"]
    assert meta["format"] == "CSV"
    assert meta["rowCount"] == 2
    assert meta["speciesColumn"] == "species"
    assert meta["longitudeColumn"] == "longitude"
    assert meta["latitudeColumn"] == "latitude"
    assert result["reviewCodes"] == []


def test_inspect_csv_missing_columns():
    from sdmflow_inspectors.csv_inspector import inspect_csv

    with tempfile.NamedTemporaryFile(mode="w", suffix=".csv", delete=False, newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["id", "value", "notes"])
        writer.writerow(["1", "42", "test"])
        path = Path(f.name)

    result = inspect_csv(path)
    assert result["ok"] is True

    meta = result["metadata"]["occurrence"]
    assert meta["speciesColumn"] == ""
    assert meta["longitudeColumn"] == ""
    assert meta["latitudeColumn"] == ""
    assert "W-DATA-SPECIES-COLUMN-NOT-DETECTED" in result["reviewCodes"]
    assert "W-DATA-COORDINATE-COLUMNS-NOT-DETECTED" in result["reviewCodes"]


def test_inspect_csv_case_insensitive():
    from sdmflow_inspectors.csv_inspector import inspect_csv

    with tempfile.NamedTemporaryFile(mode="w", suffix=".csv", delete=False, newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["ScientificName", "Lon", "Lat"])
        writer.writerow(["Test species", 10.0, 20.0])
        path = Path(f.name)

    result = inspect_csv(path)
    assert result["ok"] is True

    meta = result["metadata"]["occurrence"]
    assert meta["speciesColumn"] == "ScientificName"
    assert meta["longitudeColumn"] == "Lon"
    assert meta["latitudeColumn"] == "Lat"


def test_inspect_csv_empty():
    from sdmflow_inspectors.csv_inspector import inspect_csv

    with tempfile.NamedTemporaryFile(mode="w", suffix=".csv", delete=False, newline="") as f:
        path = Path(f.name)

    result = inspect_csv(path)
    assert result["ok"] is False


# -- Worker integration test --


def test_worker_inspect_csv():
    from sdmflow_inspectors.worker import main

    with tempfile.NamedTemporaryFile(mode="w", suffix=".csv", delete=False, newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["species", "lon", "lat"])
        writer.writerow(["Test sp", 1.0, 2.0])
        path = f.name

    stdin = StringIO(json.dumps({"operation": "inspect", "path": path}))
    stdout = StringIO()
    exit_code = main(stdin=stdin, stdout=stdout)

    assert exit_code == 0
    stdout.seek(0)
    response = json.loads(stdout.readline())
    assert response["ok"] is True
    assert "occurrence" in response["metadata"]

def test_index_and_year_are_not_coordinates(tmp_path):
    from sdmflow_inspectors.csv_inspector import inspect_csv
    p = tmp_path / "ambiguous.csv"
    p.write_text("species,index,year\nA,12,2025\n",encoding="utf-8")
    assert "W-DATA-COORDINATE-COLUMNS-NOT-DETECTED" in inspect_csv(p)["reviewCodes"]


def test_array_request_returns_structured_error():
    from sdmflow_inspectors.worker import main
    out = StringIO()
    assert main(StringIO("[]"), out) == 1
    result = json.loads(out.getvalue())
    assert not result["ok"] and result["reviewCodes"] == []
