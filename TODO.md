# sdmflow TODO

This backlog is ordered by delivery milestones. Checked items are implemented
and verified. Each milestone should remain independently testable.

## M0: Repository Foundation

- [ ] Create Rust workspace and `sdmflow` CLI crate.
- [ ] Add Python plugin SDK package and worker handshake.
- [ ] Define project layout, local import manifest, and diagnostic schemas.
- [ ] Add CI skeleton for Rust formatting/tests and Python tests.
- [ ] Document Windows development bootstrap with Rust installed on `D:` or
  `E:`.

## M1: Intelligent Local Import

- [ ] Accept pasted Windows file paths, quoted paths, multiple paths, and
  directories.
- [ ] Scan occurrence tables, raster directories, vector files, CV tables, and
  `maxent.jar`.
- [ ] Classify results as `READY`, `REVIEW_REQUIRED`, `BLOCKED`, or `IGNORED`.
- [ ] Validate coordinates, CRS, raster resolution, extent, `NA`, scenario
  variable parity, and SHA-256.
- [ ] Write a normalized `dataset-manifest.yaml` without changing source files.
- [ ] Emit stable `E-DATA-*` and `W-DATA-*` diagnostics.

## M2: Runtime Doctor And Resource Guard

- [ ] Detect CPU budget, RAM limit, available disk, Java, MAXENT JAR, Python
  environment, CUDA, ROCm, Metal, and DirectML.
- [ ] Report whether a GPU exists, is compatible, is supported by a plugin, and
  is actually used by a task.
- [ ] Prevent nested CPU oversubscription.
- [ ] Reduce raster chunk size before failing cleanly at the RAM ceiling.
- [ ] Pause before a stage when projected disk usage exceeds the configured
  threshold.

## M3: Occurrence Cleaning And Spatial Review

- [ ] Implement deterministic coordinate checks and a review queue.
- [ ] Keep thinning as a separate approved operation.
- [ ] Add QGIS Processing Provider actions for occurrence review and accessible
  area `M` approval.
- [ ] Generate audit tables for ODMAP provenance.

## M4: Spatial Validation And Background Sampling

- [ ] Implement strict nested spatial CV.
- [ ] Add `random`, `disk`, `sre`, `user.defined`, `kde-weighted`,
  `target-group`, and `spatial-stratified` PA/background strategies.
- [ ] Validate fold geometry and detect spatial leakage.
- [ ] Checkpoint outer fold, PA repetition, model, and tuning trial tasks.

## M5: First Model Batch

- [ ] Implement plugin contracts for `GLM`, `CTA`, `RF`, `RFd`, `SRE`,
  `XGBoost`, `ANN/DNN`, and Java `MAXENT`.
- [ ] Support local registered and audited bundled MAXENT JAR modes.
- [ ] Constrain Java heap size using the stage RAM budget.
- [ ] Add capability declarations for CPU, CUDA, checkpoints, and parameter
  spaces.

## M6: Ensemble And Projection

- [ ] Add multi-metric AND filters and the complete binary metric registry.
- [ ] Add `EMmean`, `EMmedian`, `EMwmean`, `EMca`, `EMcv`, `EMci`, `EMmode`,
  and `EMfreq`.
- [ ] Retain raw, binary, and filtered projection artifacts.
- [ ] Project rasters by resumable chunks with scratch cleanup.
- [ ] Add MESS, ExDet, clamp, uncertainty, and centroid-shift diagnostics.

## M7: ODMAP And Mapping

- [ ] Export ODMAP HTML, Markdown, JSON, and CSV reports.
- [ ] Ship QML styles and QPT templates for suitability, future change,
  uncertainty, clamp/MESS/ExDet, centroid shift, and multi-scenario layouts.
- [ ] Add QGIS Processing Provider actions to render approved report maps.

## M8: Conversational CLI

- [ ] Add project shell commands: `/doctor`, `/import`, `/run`, `/pause`,
  `/resume`, `/status`, `/diagnose`, `/artifacts`, `/open-qgis`, and `/report`.
- [ ] Parse natural-language requests into deterministic command proposals.
- [ ] Show configuration diffs and request confirmation before expensive or
  destructive actions.
- [ ] Preserve non-interactive commands and machine-readable JSON output for
  servers and AI agents.

