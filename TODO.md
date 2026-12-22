# sdmflow TODO

Historical checklist only. Check marks predate the integrity audit. See [the current development plan](docs/development-plan.md) for verified status.

## M0: Repository Foundation

- [x] Create Rust workspace and `sdmflow` CLI crate.
- [x] Add Python plugin SDK package and worker handshake.
- [x] Define project layout, local import manifest, and diagnostic schemas.
- [x] Add CI skeleton for Rust formatting/tests and Python tests.
- [x] Document Windows development bootstrap with Rust installed on `D:` or
  `E:`.

## M1: Intelligent Local Import

- [x] Accept pasted Windows file paths, quoted paths, multiple paths, and
  directories.
- [x] Scan occurrence tables, raster directories, vector files, CV tables, and
  `maxent.jar`.
- [x] Classify results as `READY`, `REVIEW_REQUIRED`, `BLOCKED`, or `IGNORED`.
- [x] Validate coordinates, CRS, raster resolution, extent, `NA`, scenario
  variable parity, and SHA-256.
- [x] Write a normalized `dataset-manifest.yaml` without changing source files.
- [x] Emit stable `E-DATA-*` and `W-DATA-*` diagnostics.

## M2: Runtime Doctor And Resource Guard

- [x] Detect CPU budget, RAM limit, available disk, Java, MAXENT JAR, Python
  environment, CUDA, ROCm, Metal, and DirectML.
- [x] Report whether a GPU exists, is compatible, is supported by a plugin, and
  is actually used by a task.
- [x] Prevent nested CPU oversubscription.
- [x] Reduce raster chunk size before failing cleanly at the RAM ceiling.
- [x] Pause before a stage when projected disk usage exceeds the configured
  threshold.

## M3: Occurrence Cleaning And Spatial Review

- [x] Implement deterministic coordinate checks and a review queue.
- [x] Keep thinning as a separate approved operation.
- [ ] Add QGIS Processing Provider actions for occurrence review and accessible
  area `M` approval.
- [x] Generate audit tables for ODMAP provenance.

## M4: Spatial Validation And Background Sampling

- [x] Implement strict nested spatial CV.
- [x] Add `random`, `disk`, `sre`, `user.defined`, `kde-weighted`,
  `target-group`, and `spatial-stratified` PA/background strategies.
- [x] Validate fold geometry and detect spatial leakage.
- [x] Checkpoint outer fold, PA repetition, model, and tuning trial tasks.

## M4.5: Export And Map Generation

- [x] Export filtered occurrence CSV.
- [x] Export CV blocks as GeoJSON (with fold_id and record_count).
- [x] Export background points CSV (with fold assignment).
- [x] Export study area M boundary as GeoJSON.
- [x] Generate QGIS maps: global points, points+M, CV blocks, per-block BG.
- [x] Interactive CLI prompts with defaults.
- [x] Output to `sdm_output/` directory.

## M5: First Model Batch

- [x] Implement plugin contracts for `GLM`, `CTA`, `RF`, `RFd`, `SRE`,
  `XGBoost`, `ANN/DNN`, and Java `MAXENT`.
- [x] XGBoost: gradient boosting decision trees.
- [x] ANN/DNN: feedforward neural network with backpropagation.
- [x] MAXENT: Java integration via subprocess.
- [x] Projection engine: 4 scenarios (same climate/region, global, future, paleoclimate).
- [ ] Support local registered and audited bundled MAXENT JAR modes.
- [ ] Constrain Java heap size using the stage RAM budget.
- [ ] Add capability declarations for CPU, CUDA, checkpoints, and parameter
  spaces.

## M6: Ensemble And Projection

- [x] Add multi-metric AND filters and the complete binary metric registry.
- [x] Add `EMmean`, `EMmedian`, `EMwmean`, `EMca`, `EMcv`, `EMci`, `EMmode`,
  and `EMfreq`.
- [x] Retain raw, binary, and filtered projection artifacts.
- [x] Project rasters by resumable chunks with scratch cleanup.
- [x] Add MESS, ExDet, clamp, uncertainty, and centroid-shift diagnostics.

## M7: ODMAP And Mapping

- [x] Export ODMAP HTML, Markdown, JSON, and CSV reports.
- [x] Ship QML styles and QPT templates for suitability, future change,
  uncertainty, clamp/MESS/ExDet, centroid shift, and multi-scenario layouts.
- [x] Add QGIS Processing Provider actions to render approved report maps.

## M7.5: Incremental ODMAP Workflow

- [x] Workflow state management (`workflow_state.yaml`).
- [x] Each step auto-updates state: import → clean → CV → train → ensemble → project.
- [x] `state_to_odmap()` converts workflow state to ODMAP audit at any point.
- [x] `print_progress()` shows visual workflow progress.
- [x] Load-or-create pattern: resume from existing state file.
- [x] Full workflow integration tests (10 tests).

## M8: Conversational CLI

- [x] Add project shell commands: `/doctor`, `/import`, `/clean`, `/cv`,
  `/train`, `/tune`, `/ensemble`, `/project`, `/export`, `/report`, `/status`,
  `/seed`, `/help`, `/quit`.
- [x] Parse natural-language requests into deterministic command proposals.
- [x] Show configuration diffs and request confirmation before expensive or
  destructive actions.
- [x] Preserve non-interactive commands and machine-readable JSON output for
  servers and AI agents.
