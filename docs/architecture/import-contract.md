# Import Contract

`sdmflow import` turns pasted local paths into a normalized, reviewable dataset
manifest before an expensive modeling stage starts. The first contract version
is `1.0.0` and is defined by
[`schemas/dataset-manifest.schema.json`](../../schemas/dataset-manifest.schema.json).

## Scan Flow

1. Accept one or more pasted file or directory paths. Windows paths may be
   quoted and may contain spaces.
2. Record the paths exactly as scan inputs in `scan.requestedPaths`.
3. Walk requested directories when `scan.recursive` is `true`.
4. Emit one `sources` entry for each recognized or explicitly ignored item.
5. Calculate SHA-256 for every discovered file.
6. Write the normalized manifest to the project workspace and present review
   messages before downstream computation.

Directories are scan roots. Their contents are represented as individual file
sources so each file has an auditable SHA-256. The importer must not write into
a requested directory merely because it was scanned.

## Read-Only Sources

Original source datasets are immutable inputs. A conforming manifest declares:

```yaml
sourcePolicy:
  originalsReadOnly: true
  derivedOutputsOnly: true
```

Every source entry also declares `readOnly: true`. Cleaning decisions,
reprojections, raster alignment, thinning, and other transformations must write
new derived artifacts in the project workspace. They must never modify,
rename, or delete scanned source files.

## Roles And Metadata

Each source has one detected `role`. Known modeling roles require typed
metadata:

| Role | Required metadata |
| --- | --- |
| `OCCURRENCE_TABLE` | `metadata.occurrence` |
| `PREDICTOR_RASTER`, `PROJECTION_RASTER` | `metadata.raster` |
| `STUDY_AREA_VECTOR`, `CV_FOLDS_VECTOR`, `BACKGROUND_VECTOR` | `metadata.vector` |
| `CV_TABLE` | `metadata.table` |
| `MAXENT_JAR` | `metadata.maxent` |

`AUXILIARY`, `UNKNOWN`, and `SCAN_ROOT` allow the scanner to preserve useful
audit context without pretending that every discovered path is a modeling
input.

## Import Status

Each source is classified independently:

| Status | Meaning |
| --- | --- |
| `READY` | Recognized, validated, and usable without manual action. |
| `REVIEW_REQUIRED` | Recognized, but modeling must wait for an explicit review decision. |
| `BLOCKED` | Invalid, missing, unreadable, or incompatible with the requested workflow. |
| `IGNORED` | Deliberately excluded from modeling while remaining visible in the audit trail. |

The importer should refuse to start modeling while required inputs are
`BLOCKED`. It should request approval before using required inputs marked
`REVIEW_REQUIRED`.

## Review Messages

`reviewMessages` is the normalized review queue. A source links to messages
through `reviewMessageIds`. Codes are stable identifiers such as
`W-DATA-COORDINATE-OUTLIER`; human-readable text may improve over time without
breaking automation.

Use:

- `E-DATA-*` for blocking data problems.
- `W-DATA-*` for decisions that require review.
- `I-DATA-*` for audit information, including intentionally ignored files.

The schema cannot enforce cross-array references. Importer implementations must
verify that each `reviewMessageIds` value exists and that each optional
`sourceId` points to an emitted source.

## Import Diagnostics

Import failures and warnings should also emit
[`schemas/diagnostic-event.schema.json`](../../schemas/diagnostic-event.schema.json)
events. The diagnostic payload keeps a stable code, stage, resource snapshot
and timeline, checkpoint state, artifact states, redacted command summary,
suggested fixes, and an optional raw stderr path. Keep raw stderr out of the
event body so consumers can inspect it deliberately without leaking it into
normal logs.

## Compatibility

Consumers must reject unsupported major `schemaVersion` values. Optional
integration-specific data belongs under `extensions` with a namespaced key.
Do not add ad hoc top-level fields.

See
[`examples/dataset-manifest.example.yaml`](../../examples/dataset-manifest.example.yaml)
for a Windows local-path example.
