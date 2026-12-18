## [0.0.4] - 2026-12-18

### 🚀 Features

- Inspect static workflow source through the CLI ([#21](https://github.com/ectorial/wsr/issues/21))
- Inspect and validate static job dependencies ([#22](https://github.com/ectorial/wsr/issues/22))
- Inspect explicit step identities ([#24](https://github.com/ectorial/wsr/issues/24))
- Inspect literal runner label lists ([#25](https://github.com/ectorial/wsr/issues/25))
- Inspect manual workflow input declarations ([#26](https://github.com/ectorial/wsr/issues/26))
- Inspect unevaluated workflow run names ([#27](https://github.com/ectorial/wsr/issues/27))
- Inspect requested workflow and job permissions (B-3) ([#33](https://github.com/ectorial/wsr/issues/33))
- Inspect job timeout-minutes and step shell (B-4) ([#34](https://github.com/ectorial/wsr/issues/34))
- Inspect step env, with and working-directory (B-5) ([#35](https://github.com/ectorial/wsr/issues/35))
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

### 🐛 Bug Fixes

- Classify inspection failures with provisional typed errors ([#29](https://github.com/ectorial/wsr/issues/29))
- Render one-based inspection routes and validate job IDs first ([#30](https://github.com/ectorial/wsr/issues/30))
- Classify inspection expressions by schema context (architecture review run 2) ([#38](https://github.com/ectorial/wsr/issues/38))
- Classify converted scalar values by schema (architecture review run 3) ([#43](https://github.com/ectorial/wsr/issues/43))
- Diagnostic text matches category (architecture review run 4) ([#50](https://github.com/ectorial/wsr/issues/50))
- Job ID length and reserved prefix; call-job scan fallback category (architecture review run 5) ([#57](https://github.com/ectorial/wsr/issues/57))
- Matrix keys unique ignoring case; strategy docs and PATH traps (architecture review run 6) ([#61](https://github.com/ectorial/wsr/issues/61))
- *(gha)* Bound repeated run scripts during YAML decoding ([#95](https://github.com/ectorial/wsr/issues/95))

### 📚 Documentation

- Separate provisioning, execution, and evidence architecture ([#17](https://github.com/ectorial/wsr/issues/17))
- Clarify scaffold dispositions and paused implementation ([#19](https://github.com/ectorial/wsr/issues/19))
- Centralize project context and documentation navigation ([#20](https://github.com/ectorial/wsr/issues/20))

### 🧪 Testing

- Align TDD with manual workflow dogfooding ([#14](https://github.com/ectorial/wsr/issues/14))
- Characterize the GHA inspection compiler in its owning crate ([#31](https://github.com/ectorial/wsr/issues/31))
## [xtask-v0.0.1] - 2026-10-07

### 🚜 Refactor

- Restructure as cargo workspace with wsr-* crate scaffold ([#1](https://github.com/ectorial/wsr/issues/1))
- Recreate WSR from rust-template

### 📚 Documentation

- Align WSR status and redesign documentation
