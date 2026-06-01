# sdmflow

`sdmflow` is an ensemble species distribution modeling toolkit designed for
large raster projections without an R runtime.

The project is starting from an executable foundation:

- Rust core for scheduling, resource limits, checkpoints, diagnostics, and
  chunked raster workflows.
- Python worker SDK for machine-learning plugins and PyQGIS integration.
- Java worker integration for MAXENT.
- Conversation-first CLI with deterministic commands underneath.
- Local-first data import: paste source paths, inspect them, and approve a
  normalized manifest before expensive computation starts.

## Status

This repository is under active development. The current milestone establishes
the runnable project structure and import-contract foundation. See
[TODO.md](TODO.md).

## Development Quick Start

Open the checked-in VS Code workspace:

```powershell
code .\sdmflow.code-workspace
```

Then run `Terminal > Run Task > doctor: development environment`. The workspace
also provides `bootstrap: python`, `test: rust`, `test: python`, and
`verify: all`. The Windows setup details live in
[docs/development.md](docs/development.md).

## Planned CLI

```text
sdmflow init
sdmflow doctor
sdmflow open E:\projects\tuta-absoluta
sdmflow import E:\SDM_data\Tuta_absoluta
sdmflow run
sdmflow pause
sdmflow resume
sdmflow diagnose
```

The interactive shell will also accept requests such as:

```text
> 检查 E:\SDM_data\Tuta_absoluta 是否可以用于建模
> 使用 8 个 CPU 核心，最多占用 24 GiB 内存
> 从上次 checkpoint 继续
```

## Design Constraints

- No R runtime dependency.
- Original input files remain read-only.
- Resource budgets are explicit and enforced.
- Long-running tasks are resumable.
- Errors and warnings use stable codes and emit AI-agent-friendly diagnostic
  bundles.
- Model implementations are plugins. Rust, Python, and Java workers are all
  supported behind typed contracts.
