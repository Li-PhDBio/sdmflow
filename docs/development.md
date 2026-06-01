# Development Setup

This bootstrap targets Windows, Rust stable, Python 3.11+, and Java 11 or
newer. The repository intentionally has no R runtime dependency.

## Rust On `E:`

Keep the Rust toolchain outside the system drive:

```powershell
[Environment]::SetEnvironmentVariable('RUSTUP_HOME', 'E:\toolchains\rust\rustup', 'User')
[Environment]::SetEnvironmentVariable('CARGO_HOME', 'E:\toolchains\rust\cargo', 'User')
$env:RUSTUP_HOME = 'E:\toolchains\rust\rustup'
$env:CARGO_HOME = 'E:\toolchains\rust\cargo'
E:\toolchains\rustup-init.exe -y --default-toolchain stable --profile minimal
rustup component add rustfmt clippy
```

Download `rustup-init.exe` from
[`rustup.rs`](https://rustup.rs/) to `E:\toolchains\rustup-init.exe`
before running the commands.

Install the Microsoft C++ Build Tools for the MSVC target if they are not
already available. Open a new terminal after setting persistent environment
variables, then verify:

```powershell
rustc --version
cargo --version
rustfmt --version
```

The checked-in VS Code terminal profile sets `RUSTUP_HOME`, `CARGO_HOME`, and
`PATH` for this project. Run the `doctor: development environment` task if a
new terminal cannot resolve the toolchain.

## Python Virtual Environment

Create a repository-local virtual environment:

```powershell
$env:UV_CACHE_DIR = 'E:\toolchains\uv-cache'
$env:UV_PYTHON_INSTALL_DIR = 'E:\toolchains\python'
uv python install 3.12
uv venv --python 3.12 .venv
uv pip install --python .\.venv\Scripts\python.exe -e .\python pytest ruff jsonschema pyyaml
```

The SDK supports Python 3.11 and newer. Keep worker dependencies inside
`.venv`; do not install them globally.

## Java 11 And MAXENT

MAXENT integration runs behind the Java worker interface and requires Java 11
or newer:

```powershell
java -version
where.exe java
```

A local `maxent.jar` remains a read-only source. Its path, detected version,
distribution mode, and SHA-256 belong in the dataset manifest and require
review before use.

## Optional CUDA Inspection

GPU support is optional and plugin-specific. Check an NVIDIA installation with:

```powershell
nvidia-smi
nvcc --version
```

The presence of a GPU or CUDA toolkit does not imply that a model plugin can or
will use it. Runtime diagnostics should report compatibility and actual task
usage separately.

## VS Code

Open the checked-in workspace:

```powershell
code .\sdmflow.code-workspace
```

Recommended extensions are declared in `.vscode\extensions.json`. The checked-in
settings select `.\.venv\Scripts\python.exe` as the Python interpreter and
connect YAML files to the manifest schema.

The task panel includes:

- `bootstrap: python`
- `doctor: development environment`
- `test: rust`
- `test: python`
- `verify: all`

## Verification

Run the same checks as CI from the repository root:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python -m pytest python/tests -q -p no:cacheprovider
python -m json.tool schemas\dataset-manifest.schema.json > $null
python -m json.tool schemas\diagnostic-event.schema.json > $null
```
