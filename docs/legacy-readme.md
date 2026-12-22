> Historical CLI documentation at f401295. Several claimed features were simulated. Do not use as release documentation.

# sdmflow

Fast, extensible ensemble species distribution modeling toolkit with a Rust core.

sdmflow is an independent SDM platform — no R dependency. It replaces biomod2 with a modern architecture that solves three critical problems: slow training, out-of-memory projection, and no-resume-after-failure.

## Features

- **6 modeling algorithms**: GLM, CTA, Random Forest, XGBoost, ANN/DNN, MAXENT
- **8 ensemble methods**: mean, median, weighted mean, committee averaging, CV, CI, mode, frequency
- **blockCV-style spatial validation**: cluster, spatial block, buffer LOO, NNDM
- **4 projection scenarios**: current→region, current→global, future climate, paleoclimate
- **MESS/ExDet diagnostics**: multivariate environmental similarity and extrapolation detection
- **Incremental ODMAP reporting**: HTML, Markdown, JSON, CSV at any workflow stage
- **Interactive CLI shell**: 14 commands with natural language parsing
- **Resumable checkpoints**: save/restore at any step
- **QGIS integration**: Processing Provider, map generation, QML styles

## Architecture

```
┌─────────────────────────────────────────────────┐
│              Interactive Shell (M8)              │
│         /import /clean /cv /train /project       │
├─────────────────────────────────────────────────┤
│              Core Engine (Rust)                  │
│  ┌───────┐ ┌───────┐ ┌───────┐ ┌─────────────┐ │
│  │Import │ │Clean  │ │Models │ │  Ensemble   │ │
│  │Scanner│ │Thinner│ │6 algo │ │  8 methods  │ │
│  └───────┘ └───────┘ └───────┘ └─────────────┘ │
│  ┌───────┐ ┌───────┐ ┌───────┐ ┌─────────────┐ │
│  │CV/PA  │ │Tuning │ │Project│ │   Report    │ │
│  │blockCV│ │Search │ │4 scene│ │  ODMAP      │ │
│  └───────┘ └───────┘ └───────┘ └─────────────┘ │
├─────────────────────────────────────────────────┤
│              External Interfaces                │
│  Python Workers · QGIS Processing · Java MAXENT │
└─────────────────────────────────────────────────┘
```

## Installation

### Prerequisites

| Component | Version | Purpose |
|-----------|---------|---------|
| Rust | 1.96+ | Core engine |
| Python | 3.11+ | Inspectors, QGIS integration |
| Java | 11+ | MAXENT model |
| QGIS | 3.30+ | Raster/vector I/O, map generation |
| NVIDIA GPU | Optional | GPU-accelerated training (CUDA) |

### Quick Install (Windows)

```bash
# Clone repository
git clone https://github.com/Li-PhDBio/sdmflow.git
cd sdmflow

# Build release binary
cargo build --release

# Run installer (adds to PATH)
install.bat
```

### Manual Install

```bash
# Copy binary to a directory in PATH
copy target\release\sdmflow.exe D:\tools\sdmflow\

# Add D:\tools\sdmflow to your PATH
# Win+R → sysdm.cpl → Advanced → Environment Variables → Add to PATH
```

### Python Dependencies

```bash
cd python
pip install -e ".[inspectors]"
```

Required packages: `pandas`, `numpy`, `shapely`, `pyproj`, `geopandas`, `pyogrio`, `pydantic`, `PyYAML`, `rich`, `tqdm`

## Usage

### Interactive Shell (Recommended)

```bash
# Start with species name
sdmflow shell --species "Tuta absoluta"

# Start with project directory
sdmflow shell --project E:\SDM_data\Tuta_absoluta
```

The shell provides 14 slash commands:

```
╔══════════════════════════════════════════════════════════╗
║                    Available Commands                    ║
╠══════════════════════════════════════════════════════════╣
║ /doctor        Check environment & resources            ║
║ /import        Import data sources                      ║
║ /clean         Clean occurrence data                    ║
║ /cv            Configure cross-validation & PA          ║
║ /train         Train models                             ║
║ /tune          Hyperparameter tuning                    ║
║ /ensemble      Configure ensemble method                ║
║ /project       Configure projection                    ║
║ /export        Export data and maps                     ║
║ /report        Generate ODMAP report                    ║
║ /status        Show workflow progress                   ║
║ /seed          Set global random seed                   ║
║ /help          Show this help                           ║
║ /quit          Exit sdmflow                             ║
╚══════════════════════════════════════════════════════════╝
```

Natural language also works:

```
sdmflow > import data from E:\SDM_data\Tuta_absoluta
sdmflow > clean the occurrence data
sdmflow > train a random forest
sdmflow > project to China under SSP245
sdmflow > show me the current progress
```

### Command-Line Mode

```bash
# Environment check
sdmflow doctor

# Import data
sdmflow import --recursive E:\SDM_data\Tuta_absoluta

# Clean occurrences
sdmflow clean occurrences.csv --species "Tuta absoluta" --thin-km 10 --audit

# Export and generate maps
sdmflow export cleaned.csv --study-area study_area.gpkg

# Generate ODMAP report
sdmflow report
```

## Models

| Model | Algorithm | GPU | Description |
|-------|-----------|-----|-------------|
| **GLM** | Logistic regression | No | IRLS with L2 regularization |
| **CTA** | Decision tree | No | Gini impurity, recursive splitting |
| **RF** | Random Forest | No | Bootstrap aggregating, OOB scoring |
| **XGBoost** | Gradient boosting | No | Sequential trees, logistic loss |
| **ANN/DNN** | Neural network | Yes | Backpropagation, configurable layers |
| **MAXENT** | Maximum entropy | No | Java integration via subprocess |

All models implement the `SdmModel` trait:

```rust
pub trait SdmModel: Send + Sync {
    fn name(&self) -> &str;
    fn train(&mut self, data: &TrainingData) -> Result<(), String>;
    fn predict(&self, features: &[Vec<f64>]) -> Result<Prediction, String>;
    fn variable_importance(&self) -> Option<Vec<(String, f64)>>;
    fn save(&self) -> Result<Vec<u8>, String>;
    fn load(&mut self, data: &[u8]) -> Result<(), String>;
    fn clone_box(&self) -> Box<dyn SdmModel>;
}
```

## Cross-Validation

blockCV-style spatial validation with 5 strategies:

| Strategy | Function | Description |
|----------|----------|-------------|
| Cluster Spatial | `cv_cluster` | k-means on lon/lat coordinates |
| Cluster Environmental | `cv_cluster` | k-means on scaled raster values |
| Spatial Block | `cv_spatial` | Grid-based spatial blocking |
| Buffer LOO | `cv_buffer` | Leave-one-out with spatial buffer |
| NNDM | `cv_nndm` | Nearest neighbour distance matching |

## Ensemble Methods

| Method | Code | Description |
|--------|------|-------------|
| Mean | `EMmean` | Arithmetic mean of probabilities |
| Median | `EMmedian` | Median of probabilities |
| Weighted Mean | `EMwmean` | Weighted by evaluation metric (TSS) |
| Committee Averaging | `EMca` | Binary vote, proportion positive |
| Coefficient of Variation | `EMcv` | Uncertainty measure (std/mean) |
| Confidence Interval | `EMci` | 95% CI width |
| Mode | `EMmode` | Majority vote |
| Frequency | `EMfreq` | Proportion of models predicting presence |

## Projection Scenarios

| Scenario | Training | Target | Example |
|----------|----------|--------|---------|
| Same Climate + Region | Climate A × M | Climate A × X | Current climate in China |
| Same Climate + Global | Climate A × M | Climate A × Global | Current global distribution |
| Future Climate | Climate A × M | Climate B × X/Global | SSP245 2050 |
| Paleoclimate | Climate A × M | Climate C × X/Global | LGM distribution |

Predefined regions: Global, China, Asia, Europe, Africa, North/South America, Oceania

Predefined climates: WorldClim Current (1970-2000), SSP126/245/585 (2041-2060)

## Project Structure

```
sdmflow/
├── crates/sdmflow-cli/
│   ├── src/
│   │   ├── main.rs              — CLI entry point
│   │   ├── shell.rs             — Interactive REPL
│   │   ├── workflow.rs          — Incremental state management
│   │   ├── scanner.rs           — File scanning & role detection
│   │   ├── cleaning.rs          — Coordinate validation & dedup
│   │   ├── thinning.rs          — Spatial thinning
│   │   ├── cv.rs                — Spatial cross-validation
│   │   ├── pa.rs                — Background sampling
│   │   ├── model_trait.rs       — SdmModel trait
│   │   ├── model_glm.rs         — GLM implementation
│   │   ├── model_cta.rs         — Decision tree
│   │   ├── model_rf.rs          — Random Forest
│   │   ├── model_xgboost.rs     — XGBoost
│   │   ├── model_ann.rs         — Neural network
│   │   ├── model_maxent.rs      — MAXENT (Java)
│   │   ├── ensemble.rs          — Ensemble methods
│   │   ├── projection.rs        — Raster projection
│   │   ├── projection_engine.rs — 4 projection scenarios
│   │   ├── report.rs            — ODMAP report generation
│   │   ├── doctor.rs            — System detection
│   │   ├── guard.rs             — Resource guard
│   │   ├── tuning.rs            — Hyperparameter tuning
│   │   ├── checkpoint.rs        — Resumable checkpoints
│   │   ├── manifest.rs          — Import manifest schema
│   │   ├── inspector.rs         — Python worker bridge
│   │   ├── export_cmd.rs        — Export command
│   │   ├── import_cmd.rs        — Import command
│   │   └── odmap.rs             — ODMAP data structure
│   └── tests/
│       └── help.rs              — Integration tests
├── python/
│   ├── src/sdmflow_inspectors/
│   │   ├── worker.py            — Inspector worker
│   │   ├── csv_inspector.py     — CSV analysis
│   │   ├── raster_inspector.py  — Raster analysis (GDAL)
│   │   ├── vector_inspector.py  — Vector analysis (pyogrio)
│   │   ├── maxent_inspector.py  — MAXENT JAR analysis
│   │   ├── map_generator.py     — QGIS map generation
│   │   └── qgis_provider.py     — QGIS Processing Provider
│   └── tests/
├── schemas/
│   ├── dataset-manifest.schema.json
│   └── diagnostic-event.schema.json
├── docs/
│   └── architecture.md          — Module topology
├── Cargo.toml
├── install.bat
├── TODO.md
└── README.md
```

## Evaluation Metrics

| Metric | Formula | Interpretation |
|--------|---------|----------------|
| AUC | Mann-Whitney U | Discrimination ability (0.5=random, 1.0=perfect) |
| TSS | Sensitivity + Specificity - 1 | True Skill Statistic (0=random, 1=perfect) |
| Kappa | (observed-expected)/(1-expected) | Agreement beyond chance |
| Sensitivity | TP/(TP+FN) | True positive rate |
| Specificity | TN/(TN+FP) | True negative rate |

## ODMAP Report

The ODMAP framework (Zurell et al. 2020) structures SDM reporting:

- **O** — Occurrence: data source, records, cleaning, thinning
- **D** — Design: study area, PA strategy, CV strategy
- **M** — Model: algorithms, parameters, evaluation
- **A** — Algorithm: tuning, ensemble, variable importance
- **P** — Projection: scenarios, area change, centroid shift

Reports are generated in HTML, Markdown, JSON, and CSV formats.

## Testing

```bash
# Rust tests
cargo test

# Python tests
cd python && pytest

# Linting
cargo clippy
cd python && ruff check src/
```

Current test coverage: **159 Rust tests**, **13 Python tests**.

## License

MIT

## Citation

If you use sdmflow in your research, please cite:

```bibtex
@software{sdmflow2026,
  title = {sdmflow: Fast, extensible ensemble species distribution modeling toolkit},
  author = {Li-PhDBio},
  year = {2026},
  url = {https://github.com/Li-PhDBio/sdmflow}
}
```

## Acknowledgments

- [blockCV](https://github.com/rvalavi/blockcv) — Spatial cross-validation design
- [biomod2](https://github.com/biomodhub/biomod2) — Workflow semantics reference
- [MaxEnt](https://biodiversityinformatics.amnh.org/open_source/maxent/) — Maximum entropy modeling
- [WorldClim](https://www.worldclim.org/) — Climate data
