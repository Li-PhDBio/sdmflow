"""CSV/TSV occurrence table inspector."""

from __future__ import annotations

import csv
from pathlib import Path
from typing import Any

# Column name patterns for auto-detection
SPECIES_PATTERNS = [
    "species", "sp", "species_name", "scientificname", "scientific_name",
    "taxon", "taxon_name", "binomial", "name", "occurrence_species",
]
LON_PATTERNS = [
    "lon", "longitude", "long", "x", "decimal_longitude", "decimallongitude",
    "occurrence_longitude",
]
LAT_PATTERNS = [
    "lat", "latitude", "y", "decimal_latitude", "decimallatitude",
    "occurrence_latitude",
]


def _find_column(columns: list[str], patterns: list[str]) -> str | None:
    """Find the first column matching any of the patterns (case-insensitive)."""
    lower_cols = {c.lower().strip(): c for c in columns}
    for pattern in patterns:
        if pattern in lower_cols:
            return lower_cols[pattern]
    # Partial match
    for pattern in patterns:
        for lc, orig in lower_cols.items():
            if pattern in lc:
                return orig
    return None


def inspect_csv(path: Path) -> dict[str, Any]:
    """Inspect a CSV/TSV file and extract occurrence metadata."""
    delimiter = "\t" if path.suffix.lower() == ".tsv" else ","

    # Read first chunk to detect columns and count rows
    with open(path, "r", encoding="utf-8-sig", newline="") as f:
        # Sniff dialect for the first line
        sample = f.read(8192)
        f.seek(0)

        try:
            dialect = csv.Sniffer().sniff(sample, delimiters=delimiter + ",;")
        except csv.Error:
            dialect = csv.excel
            dialect.delimiter = delimiter

        reader = csv.reader(f, dialect)
        try:
            headers = next(reader)
        except StopIteration:
            return {
                "ok": False,
                "error": "CSV file is empty",
            }

        headers = [h.strip() for h in headers]

        # Count remaining rows
        row_count = sum(1 for _ in reader)

    # Detect columns
    species_col = _find_column(headers, SPECIES_PATTERNS)
    lon_col = _find_column(headers, LON_PATTERNS)
    lat_col = _find_column(headers, LAT_PATTERNS)

    # Determine format
    fmt = "TSV" if path.suffix.lower() == ".tsv" else "CSV"

    metadata: dict[str, Any] = {
        "format": fmt,
        "rowCount": row_count,
        "columnNames": headers,
        "speciesColumn": species_col or "",
        "longitudeColumn": lon_col or "",
        "latitudeColumn": lat_col or "",
        "crs": None,  # Cannot auto-detect CRS from CSV alone
    }

    review_codes: list[str] = []

    if not species_col:
        review_codes.append("W-DATA-SPECIES-COLUMN-NOT-DETECTED")
    if not lon_col or not lat_col:
        review_codes.append("W-DATA-COORDINATE-COLUMNS-NOT-DETECTED")

    return {
        "ok": True,
        "metadata": {"occurrence": metadata},
        "reviewCodes": review_codes,
    }
