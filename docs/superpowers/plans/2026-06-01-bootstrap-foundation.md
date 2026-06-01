# Bootstrap Foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Create the first pushable `sdmflow` repository foundation with typed Rust, Python, and schema boundaries for future ensemble SDM implementation.

**Architecture:** The Rust workspace owns orchestration and the CLI boundary. Python is an out-of-process plugin SDK with a JSON-lines handshake. Versioned JSON schemas define local import manifests and stable diagnostic events so future workers and QGIS adapters share the same contract.

**Tech Stack:** Rust workspace, Python 3.11+, `pytest`, JSON Schema Draft 2020-12, GitHub Actions.

---

### Task 1: Rust Workspace And CLI Skeleton

**Files:**
- Create: `Cargo.toml`
- Create: `crates/sdmflow-cli/Cargo.toml`
- Create: `crates/sdmflow-cli/src/main.rs`
- Create: `crates/sdmflow-cli/tests/help.rs`

- [ ] **Step 1: Write the failing CLI help integration test.**
- [ ] **Step 2: Run `cargo test -p sdmflow-cli` and verify the test fails before the binary exists.**
- [ ] **Step 3: Implement a minimal dependency-free CLI supporting `--help`, `doctor`, `import`, `status`, `pause`, `resume`, and `diagnose`.**
- [ ] **Step 4: Run `cargo test -p sdmflow-cli` and verify the test passes.**

### Task 2: Python Plugin SDK Handshake

**Files:**
- Create: `python/pyproject.toml`
- Create: `python/src/sdmflow_plugin_sdk/__init__.py`
- Create: `python/src/sdmflow_plugin_sdk/protocol.py`
- Create: `python/tests/test_protocol.py`

- [ ] **Step 1: Write failing tests for protocol-version and capability handshake serialization.**
- [ ] **Step 2: Run `python -m pytest python/tests -q` and verify the missing module failure.**
- [ ] **Step 3: Implement immutable handshake types and JSON serialization.**
- [ ] **Step 4: Run `python -m pytest python/tests -q` and verify the tests pass.**

### Task 3: Import And Diagnostics Schemas

**Files:**
- Create: `schemas/dataset-manifest.schema.json`
- Create: `schemas/diagnostic-event.schema.json`
- Create: `examples/dataset-manifest.example.yaml`
- Create: `docs/architecture/import-contract.md`

- [ ] **Step 1: Define stable manifest fields for source path, detected role, status, checksums, raster metadata, occurrence metadata, and review messages.**
- [ ] **Step 2: Define stable diagnostic fields for code, severity, stage, resource snapshot, checkpoint, artifact state, redacted command summary, fixes, and raw stderr path.**
- [ ] **Step 3: Add a complete local-path import example.**
- [ ] **Step 4: Document read-only source handling and the four import result classes.**

### Task 4: CI And Development Bootstrap

**Files:**
- Create: `.github/workflows/ci.yml`
- Create: `docs/development.md`

- [ ] **Step 1: Add CI jobs for Rust format/test and Python pytest.**
- [ ] **Step 2: Document local setup with Rust installed outside the system drive, Python virtual environments, Java 11+, and optional CUDA inspection.**
- [ ] **Step 3: Document verification commands and the current limitation that Rust tests cannot run locally until the toolchain is installed.**

