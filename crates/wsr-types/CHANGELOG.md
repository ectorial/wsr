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
- Report bare on: events in source order (B-15) ([#45](https://github.com/ectorial/wsr/issues/45))
- Inspect workflow and job concurrency (B-16) ([#46](https://github.com/ectorial/wsr/issues/46))
- Inspect continue-on-error and step timeout-minutes (B-17) ([#47](https://github.com/ectorial/wsr/issues/47))
- Inspect job outputs (B-18) ([#48](https://github.com/ectorial/wsr/issues/48))
- Inspect job environment (B-19) ([#49](https://github.com/ectorial/wsr/issues/49))
- Inspect push and pull request event filters (B-22) ([#52](https://github.com/ectorial/wsr/issues/52))
- Inspect reusable-workflow call jobs (B-23) ([#53](https://github.com/ectorial/wsr/issues/53))
- Keep job/step name and runs-on expressions unevaluated (B-24) ([#54](https://github.com/ectorial/wsr/issues/54))
- Keep step run expressions unevaluated (B-28) ([#58](https://github.com/ectorial/wsr/issues/58))
- Inspect job container as source text (B-29) ([#59](https://github.com/ectorial/wsr/issues/59))
- Inspect job strategy without matrix expansion (B-30) ([#60](https://github.com/ectorial/wsr/issues/60))
- Inspect workflow description as written (B-33) ([#63](https://github.com/ectorial/wsr/issues/63))
- Inspect job cancel-timeout-minutes (B-34) ([#64](https://github.com/ectorial/wsr/issues/64))
- Inspect runs-on group/labels selectors (B-35) ([#65](https://github.com/ectorial/wsr/issues/65))
- Inspect pull request activity types (B-36) ([#66](https://github.com/ectorial/wsr/issues/66))

### 📚 Documentation

- Clarify scaffold dispositions and paused implementation ([#19](https://github.com/ectorial/wsr/issues/19))
- Record memory budget, inspection summary and Gate 1 decisions ([#32](https://github.com/ectorial/wsr/issues/32))
## [xtask-v0.0.1] - 2026-10-07

### 🚜 Refactor

- Restructure as cargo workspace with wsr-* crate scaffold ([#1](https://github.com/ectorial/wsr/issues/1))
- Recreate WSR from rust-template

### 📚 Documentation

- Align WSR status and redesign documentation
