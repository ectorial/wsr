## [0.0.4] - 2026-12-18

### 🚀 Features

- *(cli)* Add tested skeleton and sync template tooling
- Inspect static workflow source through the CLI ([#21](https://github.com/ectorial/wsr/issues/21))
- Inspect and validate static job dependencies ([#22](https://github.com/ectorial/wsr/issues/22))
- Inspect explicit step identities ([#24](https://github.com/ectorial/wsr/issues/24))
- Inspect literal runner label lists ([#25](https://github.com/ectorial/wsr/issues/25))
- Inspect manual workflow input declarations ([#26](https://github.com/ectorial/wsr/issues/26))
- Inspect unevaluated workflow run names ([#27](https://github.com/ectorial/wsr/issues/27))
- Inspect requested workflow and job permissions (B-3) ([#33](https://github.com/ectorial/wsr/issues/33))
- Inspect job timeout-minutes and step shell (B-4) ([#34](https://github.com/ectorial/wsr/issues/34))
- Inspect step env, with and working-directory (B-5) ([#35](https://github.com/ectorial/wsr/issues/35))
- Warn when a workflow exceeds GitHub's 500 KB limit (B-7) ([#37](https://github.com/ectorial/wsr/issues/37))
- Escape Unicode format characters in inspection stderr (B-9) ([#39](https://github.com/ectorial/wsr/issues/39))
- Inspect workflow and job env and defaults.run (B-11) ([#41](https://github.com/ectorial/wsr/issues/41))
- Report job and step if as unevaluated conditions (B-12) ([#42](https://github.com/ectorial/wsr/issues/42))
- Reject unknown shells and malformed action references (B-14) ([#44](https://github.com/ectorial/wsr/issues/44))
- Report bare on: events in source order (B-15) ([#45](https://github.com/ectorial/wsr/issues/45))
- Inspect workflow and job concurrency (B-16) ([#46](https://github.com/ectorial/wsr/issues/46))
- Inspect continue-on-error and step timeout-minutes (B-17) ([#47](https://github.com/ectorial/wsr/issues/47))
- Inspect job outputs (B-18) ([#48](https://github.com/ectorial/wsr/issues/48))
- Inspect job environment (B-19) ([#49](https://github.com/ectorial/wsr/issues/49))
- Reject job and dispatch input IDs repeated ignoring case (B-21) ([#51](https://github.com/ectorial/wsr/issues/51))
- Inspect push and pull request event filters (B-22) ([#52](https://github.com/ectorial/wsr/issues/52))
- Inspect reusable-workflow call jobs (B-23) ([#53](https://github.com/ectorial/wsr/issues/53))
- Keep job/step name and runs-on expressions unevaluated (B-24) ([#54](https://github.com/ectorial/wsr/issues/54))
- Require on in workflow inspection (B-25) ([#55](https://github.com/ectorial/wsr/issues/55))
- Keep step run expressions unevaluated (B-28) ([#58](https://github.com/ectorial/wsr/issues/58))
- Inspect job container as source text (B-29) ([#59](https://github.com/ectorial/wsr/issues/59))
- Inspect job strategy without matrix expansion (B-30) ([#60](https://github.com/ectorial/wsr/issues/60))
- Inspect literal matrices at any size; bound only alias amplification (B-32) ([#62](https://github.com/ectorial/wsr/issues/62))
- Inspect workflow description as written (B-33) ([#63](https://github.com/ectorial/wsr/issues/63))
- Inspect job cancel-timeout-minutes (B-34) ([#64](https://github.com/ectorial/wsr/issues/64))
- Inspect runs-on group/labels selectors (B-35) ([#65](https://github.com/ectorial/wsr/issues/65))
- Inspect pull request activity types (B-36) ([#66](https://github.com/ectorial/wsr/issues/66))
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
- *(cli)* Show declared shells and their source in step previews ([#89](https://github.com/ectorial/wsr/issues/89))
- *(cli)* Preview declared job and step timeouts in dry runs ([#92](https://github.com/ectorial/wsr/issues/92))
- *(cli)* Check declared sh and bash steps in dry runs ([#97](https://github.com/ectorial/wsr/issues/97))
- *(cli)* Preview dependency rounds with a parallel job limit ([#100](https://github.com/ectorial/wsr/issues/100))
- *(cli)* Report workflow count and configuration presence ([#102](https://github.com/ectorial/wsr/issues/102))
- *(cli)* Check a provider artifact against a SHA-256 pin offline ([#105](https://github.com/ectorial/wsr/issues/105))
- *(cli)* Bound provider digest verification with --max-bytes ([#107](https://github.com/ectorial/wsr/issues/107))
- *(cli)* Reject unresolved graph structure on request during dry runs ([#108](https://github.com/ectorial/wsr/issues/108))
- *(cli)* Verify workflow bytes before dry-run parsing ([#109](https://github.com/ectorial/wsr/issues/109))
- *(cli)* Validate a pinned WebAssembly Component without executing it ([#110](https://github.com/ectorial/wsr/issues/110))

### 🐛 Bug Fixes

- Harden inspect output boundaries and record architecture review ([#28](https://github.com/ectorial/wsr/issues/28))
- Render one-based inspection routes and validate job IDs first ([#30](https://github.com/ectorial/wsr/issues/30))
- Classify inspection expressions by schema context (architecture review run 2) ([#38](https://github.com/ectorial/wsr/issues/38))
- Classify converted scalar values by schema (architecture review run 3) ([#43](https://github.com/ectorial/wsr/issues/43))
- Diagnostic text matches category (architecture review run 4) ([#50](https://github.com/ectorial/wsr/issues/50))
- Job ID length and reserved prefix; call-job scan fallback category (architecture review run 5) ([#57](https://github.com/ectorial/wsr/issues/57))
- Matrix keys unique ignoring case; strategy docs and PATH traps (architecture review run 6) ([#61](https://github.com/ectorial/wsr/issues/61))
- *(gha)* Bound repeated run scripts during YAML decoding ([#95](https://github.com/ectorial/wsr/issues/95))

### 🚜 Refactor

- *(cli)* Validate job ordering separately from dry-run output ([#82](https://github.com/ectorial/wsr/issues/82))

### 🧪 Testing

- Establish offline validation corpus and native references ([#9](https://github.com/ectorial/wsr/issues/9))
- Accept dogfood example workflows through static inspection (B-6) ([#36](https://github.com/ectorial/wsr/issues/36))
- Guard the dogfood example workflow set (B-10) ([#40](https://github.com/ectorial/wsr/issues/40))

### ⚙️ Miscellaneous Tasks

- Build and verify a downloadable website preview on Linux ([#87](https://github.com/ectorial/wsr/issues/87))
- *(site)* Stage Pages deployment behind a repository variable ([#106](https://github.com/ectorial/wsr/issues/106))
## [xtask-v0.0.1] - 2026-10-07

### 🚜 Refactor

- Restructure as cargo workspace with wsr-* crate scaffold ([#1](https://github.com/ectorial/wsr/issues/1))
- Recreate WSR from rust-template

### 📚 Documentation

- Align WSR status and redesign documentation
