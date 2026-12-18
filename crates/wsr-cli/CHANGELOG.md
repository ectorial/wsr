## [0.0.4] - 2026-12-18

See the [breaking changes](https://github.com/ectorial/wsr/blob/wsr-v0.0.4/CHANGELOG.md#breaking-changes) for Rust API and CLI migration details.

### 🚀 Features

- *(cli)* Add tested skeleton and sync template tooling
- Inspect static workflow source through the CLI ([#21](https://github.com/ectorial/wsr/issues/21))
- *(cli)* Preview static job dependencies with run --dry-run ([#74](https://github.com/ectorial/wsr/issues/74))
- *(cli)* Preview a selected job and its transitive dependencies ([#75](https://github.com/ectorial/wsr/issues/75))
- *(cli)* Group dry-run jobs by dependency depth ([#76](https://github.com/ectorial/wsr/issues/76))
- *(cli)* Check static Linux runner labels during dry runs ([#77](https://github.com/ectorial/wsr/issues/77))
- *(cli)* Preview multiple jobs with shared prerequisites ([#78](https://github.com/ectorial/wsr/issues/78))
- *(cli)* Check remote action and workflow pins in dry runs ([#79](https://github.com/ectorial/wsr/issues/79))
- *(cli)* Trace a longest dependency chain in dry runs ([#81](https://github.com/ectorial/wsr/issues/81))
- *(cli)* Show step kinds in dry-run previews ([#83](https://github.com/ectorial/wsr/issues/83))
- *(cli)* Check Docker step digests during dry runs ([#84](https://github.com/ectorial/wsr/issues/84))
- *(cli)* List workflow files without reading their contents ([#86](https://github.com/ectorial/wsr/issues/86))
- *(cli)* Preview declared job and step timeouts in dry runs ([#92](https://github.com/ectorial/wsr/issues/92))
- *(cli)* Check declared sh and bash steps in dry runs ([#97](https://github.com/ectorial/wsr/issues/97))
- *(cli)* Preview dependency rounds with a parallel job limit ([#100](https://github.com/ectorial/wsr/issues/100))
- *(cli)* Report workflow count and configuration presence ([#102](https://github.com/ectorial/wsr/issues/102))
- *(cli)* Check a provider artifact against a SHA-256 pin offline ([#105](https://github.com/ectorial/wsr/issues/105))
- *(cli)* Bound provider digest verification with --max-bytes ([#107](https://github.com/ectorial/wsr/issues/107))
- *(cli)* Reject unresolved graph structure on request during dry runs ([#108](https://github.com/ectorial/wsr/issues/108))
- *(cli)* Verify workflow bytes before dry-run parsing ([#109](https://github.com/ectorial/wsr/issues/109))
- *(cli)* Validate a pinned WebAssembly Component without executing it ([#110](https://github.com/ectorial/wsr/issues/110))

### 🧪 Testing

- Index behavioral coverage and protect run path parsing ([#16](https://github.com/ectorial/wsr/issues/16))

## [0.0.3] - 2026-10-07

### 🚜 Refactor

- Restructure as cargo workspace with wsr-* crate scaffold ([#1](https://github.com/ectorial/wsr/issues/1))
- Recreate WSR from rust-template

### 📚 Documentation

- Align WSR status and redesign documentation
