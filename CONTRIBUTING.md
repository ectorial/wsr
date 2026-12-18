# Contributing to wsr

Thank you for your interest in contributing!

## Scope and choosing work

WSR is pre-alpha: inspection supports a small static source subset; other operational commands remain placeholders. Start with the
[README](README.md), [roadmap](docs/context/roadmap.md), and [testing guide](tests/README.md).
Bug fixes, tests, and documentation improvements are welcome. Open an issue before
starting a new execution feature or changing architecture so maintainers can confirm
scope and unresolved design choices. Never include credentials in issues or test fixtures;
report vulnerabilities through [SECURITY.md](SECURITY.md).

Consult the [crate maintenance dispositions](crates/README.md#maintenance-dispositions--november-6-2026)
before choosing placeholder implementation work. Dormant/archive-candidate packages remain preserved;
their existence does not prescribe a new subsystem. Published APIs, dependency migrations and release
participation require explicit review. Historical worker instructions do not override a later stop.

## How to contribute

1. **Fork** the repository and clone your fork locally.
2. Create a branch for your change:
   ```bash
   git checkout -b feat/your-feature
   ```
3. Make your changes and commit following **Conventional Commits**:
   ```
   feat: add workflow parser
   fix: handle missing config file
   docs: update usage examples
   ```
4. Push to your fork and open a **Pull Request** against `main`.

## Commit conventions

This project uses [Conventional Commits](https://www.conventionalcommits.org). Your commit messages directly determine the changelog, so please be descriptive.

Common prefixes:
- `feat:` — new feature
- `fix:` — bug fix
- `docs:` — documentation only
- `refactor:` — code change that neither fixes a bug nor adds a feature
- `chore:` — tooling, dependencies, config
- `ci:` — CI/CD changes

## Development setup

```bash
git clone https://github.com/<your-fork>/wsr.git
cd wsr
# Install stable Rust with rustup first. Python 3.11+ and Git must be on PATH.
# Install the components selected by rust-toolchain.toml.
rustup show
rustc --version
python3 --version
git --version
cargo xtask ci
```

`cargo xtask ci` checks formatting, locked workspace compilation and Clippy,
tests (including the offline corpus), and documentation. No optional Cargo tools,
credentials, or upstream source downloads are needed for this baseline. Use
`cargo fmt --all` to fix formatting. See [AGENTS.md](AGENTS.md) for focused commands.

Before opening a PR, run `cargo xtask ci` and `git diff --check`, explain the
behavior changed and validation results, and update affected documentation. Feature
work should follow the [TDD contract](docs/testing/strategy.md#11-tdd-and-agent-implementation-contract).
Maintainers review scope, behavior, and CI before merging; a green build alone does
not prove workflow compatibility or security enforcement.

## Test-driven development and dogfooding

Write unit tests beside Rust code and integration tests in the owning crate's `tests/`
directory. Work one behavior at a time: observe its intended failing test, implement,
then refactor with tests green. Case catalog registration is not required.

The manual-only `.github/workflows/example-*.yml` files are WSR's dogfood inputs.
Use these same workflows for real GHA-to-IR tests when translation is implemented,
then WSR execution tests when supported. Existing native reference checks do not prove
translation or execution. See [Testing WSR](tests/README.md) for layout, commands and stages.

## Preview the changelog before releasing

```bash
git cliff
```

## Questions?

Open an issue or reach out at eduferreyraok@gmail.com.

## Documentation and design changes

Use [PLAN.md](docs/context/decisions.md) for accepted decisions and open proposals, [CHECKLIST.md](docs/context/status.md)
for implementation accounting, and [ROADMAP.md](docs/context/roadmap.md) for delivery gates. The architecture
interview is not implementation-ready; documentation reconciliation does not resolve open choices.

Distinguish current scaffold, preserved prototype, accepted design, and open proposals. Do not mark
an execution feature complete because a type, flag, or documentation-only crate exists. When a change
affects the product story, update the relevant WSR guides and organization summaries together.
Keep the organization's profile/template identical and verify active relative links. Preserve
historical release notes and unpublished recovery material as history, not current support claims.

## Repository tooling

The private `tools/xtask` package is imported from rust-template. `cargo xtask ci` runs the
local equivalents of format, locked all-feature lint, tests, and warnings-denied documentation.
Optional tools are installed explicitly with `cargo xtask tools <group>` under `.xtask/tools`.
Each sync updates stable Rust, adds rustfmt/Clippy, and uses `cargo +stable install --locked` to
resolve current stable tool releases from crates.io. Working local tools take priority over
working tools on `PATH`; cargo-dist must match the configured version before use. Cargo-dist installs
from the upstream Git tag matching `dist-workspace.toml`, keeping release generation compatible.
Sync does not rewrite dependency requirements or the product MSRV. Refresh Rustup itself with
`rustup self update`.
Existing CI and documentation files are user-owned; merge updates rather than rerunning their
scaffolds over them. See [the migration record](docs/development/template-migration.md) for provenance,
release exceptions, and future update rules. Hosted jobs use `cargo xtask ci --job` with `format`,
`lint`, `docs`, or `test` so each check runs once. Ordinary `cargo xtask ci` still runs them all.
Run `python3 scripts/test-tooling.py` after building xtask to verify job isolation, dist compatibility,
and release-hook dry-run behavior without installing tools or publishing.
Run `python3 scripts/test-scaffolds.py` to verify generated test obligations in temporary
workspaces, including library/binary crates and both CLI entrypoint modes.

Weekly Dependabot updates cover Cargo dependencies and GitHub Actions. The cargo-dist-generated
release workflow stays byte-for-byte reproducible. `.github/actionlint.yaml` records five narrow
upstream ShellCheck exceptions for cargo-dist 0.33.0; review them when changing that version.

## Publish a workspace release

The weekly pre-alpha release window opens Friday at 09:00 America/Denver. Skip weeks
without verified user-facing changes. A schedule alone grants no publishing rights.
Add user-facing behavior, commands and limitations to the root Unreleased section as changes land.

The main branch requires a pull request and the format, lint, docs and test checks. Prepare
release changes on a clean release branch with a separately authorized release scope:

```sh
cargo xtask ci
cargo xtask release prepare patch --execute
```

Preparation synchronizes versions, generates changelogs and creates a local release commit and
package tags. The hook generates package notes. Before submitting the release PR, recover the
curated root notes from the pre-preparation revision, move Unreleased under the new dated version
and start a fresh Unreleased section. Copy the dated entry into the matching section of
`crates/wsr/CHANGELOG.md`, preserving older history. Commit both files on the release branch.
Check the announcement from `cargo xtask release plan --tag wsr-vX.Y.Z` against the curated
entry before publication. Block publication on mismatch. Review that diff, push the release branch, open a PR and satisfy the protected-branch
checks/review policy. A direct push to main is not the release path.

Before registry publication or tag pushes, verify that the final approved release revision is
present on main, its version/changelog contents match the approved release, and applicable
release checks passed for that revision. Cargo-release's locally prepared tags may point to a
pre-merge commit. If the merge rewrites it, stop and explicitly reconcile unpushed local tag
identities against the approved revision before proceeding. Never rewrite an already published tag.
Exact merge/tag reconciliation depends on the repository's enabled merge methods.

From the verified release checkout, perform the separately authorized registry dry run and upload:

```sh
cargo xtask release publish
cargo xtask release publish --execute
```

Inspect each approved release tag's target before pushing it individually, for example
`git push origin wsr-vVERSION`. Replace VERSION with the reviewed version. The publisher does
not push commits or tags. Private xtask and wsr-bench packages are excluded from registry uploads.

If crates.io rejects an upload, the command exits with the registry error and retry time.
After that time, rerun `cargo xtask release publish --execute`: already-published versions
are skipped. Do not rerun `prepare` to resume an upload, since it would bump versions again.
When every selected version is already published, cargo-release reports `no packages selected`
and exits nonzero; after checking the preceding skipped-version messages, no upload remains.
The publisher does not push commits or tags; run the explicit Git commands after publication.
Push any other intended package tags individually after inspection. GitHub suppresses tag push
events when more than three tags are pushed together, so `--follow-tags` is unsuitable for triggering
the binary distribution workflow. Do not delete/recreate existing remote tags to retrigger CI.
The root changelog hook generates and stages files only in execute mode (`DRY_RUN=false`);
preparation previews preserve file contents and the index.

### Recover binaries for a published tag

If a tag-triggered release run fails on a runner problem, do not move or recreate the tag. Add a
manual `workflow_dispatch` workflow that pins the tag's commit and rebuilds it with the
release workflow's dist commands, as `.github/workflows/release-recover-0.0.4.yml` does for
`wsr-v0.0.4`. Dispatch it only after the recovery PR merges. When plan, every local build and
the global build succeed, download `release-assets-*` and `release-notes`, verify the checksums
and the curated notes, then create the GitHub release from those files. The dist-workspace
`github-custom-runners` entry keeps future Apple silicon builds on a supported macOS runner.

New crates use `cargo xtask add <semantic-name>` and capabilities use `cargo xtask init`.
Generated `TEST_OBLIGATION` examples intentionally fail; replace them with meaningful
behavioral assertions before completing implementation. See [AGENTS.md](AGENTS.md).

## Validation corpus

Python 3.11+ and Git are required for the corpus integration test included in ordinary Cargo tests.
Use `cargo xtask corpus` for the offline native-reference/snapshot baseline,
`cargo xtask corpus --list` for case inventory, and `cargo xtask corpus --prepare fastapi` (or `uv`) only when you
explicitly need pinned upstream Git objects. Normal tests do not fetch sources or execute upstream
workloads. WSR product inspection/execution/security cases remain planned. Follow
[the corpus guide](tests/README.md) and [TDD handoff contract](docs/testing/strategy.md#11-tdd-and-agent-implementation-contract)
when implementing a feature from a validation case.
