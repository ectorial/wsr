# Native GitHub reference evidence

Verified October 21, 2026 at source revision
`93f910f15376a450350ac43a0ae9d35d45be3fc6` (implementation PR #9).
Both manual dispatches used `.github/workflows/example-python.yml`, job `python`,
`ubuntu-latest`, and CPython **3.13.16** as reported by setup-python.

| Input `mode` | Observed outcome | Evidence |
| --- | --- | --- |
| `pass` | Success; `test_addition` passed, `Ran 1 test`, `OK` | [Native pass run](https://github.com/ectorial/wsr/actions/runs/39575704381) |
| `fail` | Expected failure; setup succeeded, unittest step exited 1 with `AssertionError: 4 != 5 : controlled WSR example assertion`, `Ran 1 test`, `FAILED (failures=1)` | [Native failure run](https://github.com/ectorial/wsr/actions/runs/39575707814) |

These are independent **native Python** reference runs, not WSR execution or isolation evidence.
The failed conclusion is intentional and belongs only to the manually dispatched failure variant;
ordinary corpus validation asserts that this workload fails correctly and remains green.
The workflow and inputs are pinned by the recorded source revision, but the hosted runner image
and selected Python minor version can change. Rerun and record a new reference when relevant
example semantics or setup change. WSR execution cases EXE-001 and EXE-002 remain planned.

Local implementation verification also passed `cargo xtask ci`, the existing tooling/scaffold
regressions and ten corpus harness regression tests. Explicit preparation fetched both cataloged
FastAPI/uv commits and verified their workflow/license snapshots without executing upstream code.

## Shell dogfood workflow — October 25, 2026 (America/Denver)

Verified at source revision `2813537dd140f5e6d5f8d9e29ae07676e5f616b5`
(implementation PR #14), using `.github/workflows/example-shell.yml`, job `shell`,
`ubuntu-latest`, and `/usr/bin/sh -e`. Both runs were triggered manually.

| Input `mode` | Observed outcome | Evidence |
| --- | --- | --- |
| `pass` | Success; the step printed `WSR shell example passed` | [Native shell pass](https://github.com/ectorial/wsr/actions/runs/40261645085) |
| `fail` | Expected failure; the step printed `controlled WSR shell failure` and exited 1 | [Native shell failure](https://github.com/ectorial/wsr/actions/runs/40261647553) |

The Cargo integration test `workflow_examples` reads the script from this same YAML
and validates both native outcomes locally. Its manual-trigger guard also rejects
additional automatic triggers. The fail-mode GitHub conclusion is intentional;
ordinary Cargo tests assert that failure and stay green. These runs and tests do
not implement or establish GHA-to-IR translation, WSR execution, or isolation.

## GitHub and `wsr run` comparison — December 23, 2026

The same two unchanged files ran at source revision `9be41724bf7d3ad0446123404128e16e65ffa486` (PR #192)
on GitHub, by manual dispatch, and in WSR with `wsr run FILE --job steps`. The failing file then used
`exit 7`; it now uses `exit 29` (see the December 27 section).

- **GitHub:** hosted runner image `ubuntu-24.04-arm` version 20261213.212.1, shell `/usr/bin/sh -e`.
- **WSR:** a debug build of that revision on one Apple silicon Mac; the guest is BusyBox on a pinned kernel.

| | [example-vm-pass.yml](../.github/workflows/example-vm-pass.yml) | [example-vm-fail.yml](../.github/workflows/example-vm-fail.yml) |
| --- | --- | --- |
| GitHub run | [Success](https://github.com/ectorial/wsr/actions/runs/51410914758) | [Failure, as intended](https://github.com/ectorial/wsr/actions/runs/51410921382) |
| Job result | GitHub: success. WSR: exit 0 | GitHub: failure. WSR: exit 1 |
| Failing step and code (workflow numbering) | None | Both: step 2, exit code 7 |
| Steps that ran (workflow numbering) | Both: 1 and 2 | Both: 1 and 2. GitHub marks step 3 skipped; WSR does not mention it |
| Step output | Both: `first step stdout`, `first step stderr`, `second step stdout` | Both: `first step stdout`, `first step stderr`, `before exit` |

No mismatch was found in these fields. Three differences are expected:

- GitHub logs both streams together and showed step 1's stderr line before its stdout line. WSR keeps the
  streams apart, so their relative order was not compared.
- GitHub numbers its own "Set up job" step 1, so its step 3 is the workflow's step 2.
- `wsr` exits 1 for any failing step and names the step's own code on stderr.

To repeat the WSR half on Apple silicon, run `cargo test -p wsr --test vm_examples -- --ignored`.

This covers two jobs of simple `echo`, `true` and `exit` commands. It does not establish general GitHub
compatibility, matching tools or timing, or isolation. EXE-001 and EXE-002 remain planned.

## GitHub and `wsr run` comparison, exit 29 — December 27, 2026

`example-vm-fail.yml` at revision `27e0e47686b59be96d0da7a59fc7e3c998be06fa` (blob `feb00ea9b801a1b5a7d66140f972a27542a138e7`),
the file D-036 requires to exit 29, ran the same way as above. Same GitHub image and shell; WSR was a debug build of that
revision on one Apple silicon Mac (macOS 27.3.1).

| | [example-vm-fail.yml](../.github/workflows/example-vm-fail.yml) |
| --- | --- |
| GitHub run | [Failure, as intended](https://github.com/ectorial/wsr/actions/runs/52164096625) |
| Job result | GitHub: failure. WSR: exit 1 |
| Failing step and code (workflow numbering) | Both: step 2, exit code 29 (GitHub: "Process completed with exit code 29.") |
| Steps that ran (workflow numbering) | Both: 1 and 2. GitHub marks step 3 skipped |
| Step output | Both: `first step stdout`, `first step stderr`, `before exit` |

No mismatch was found in these fields; the expected differences listed for December 23 apply. The full
`vm_examples` suite passed (6 tests). This is one job of `echo` and `exit` commands, not general GitHub
compatibility or isolation evidence.

## GitHub and `wsr run` comparison, Ubuntu example — December 29, 2026

`example-vm-ubuntu.yml` at revision `412f706eb5a8890cfad19b4d3553e9fb314c0337` (PR #244; blob
`1611bf5135e56e521d19c6330af62862f1364c6b`, unchanged on both sides) ran the same way as above. WSR was a debug build of that
revision on one Apple silicon Mac (macOS 27.3.1).

| | [example-vm-ubuntu.yml](../.github/workflows/example-vm-ubuntu.yml) |
| --- | --- |
| GitHub run | [Success](https://github.com/ectorial/wsr/actions/runs/52486188854): image `ubuntu-24.04-arm` version 20261213.212.1, shell `/usr/bin/sh -e`; both steps succeeded |
| Job result | GitHub: success. WSR: exit 0, stderr only the experimental notice |
| Step output | Identical, byte for byte, after removing GitHub's timestamps and its command/shell header group: 24 lines, 758 bytes |

The output includes the whole of `/etc/os-release` (Ubuntu 24.04.5 LTS), `aarch64`, UID `1001`, `runner`,
`ls (GNU coreutils) 9.4` with its licence text, and `glibc 2.39`. The 11 `vm_examples` tests passed.

This shows the same results for six read-only lines. It does not show that the full runner image matches, nor the
kernel, installed packages, environment, timing, Bash defaults, APT or isolation.

The offline test `shipped_vm_examples_pass_wsr_run_validation` runs the `wsr` binary on each shipped `example-vm-*.yml`
file and fails if `wsr run` refuses it before the host checks. That guards only that `wsr run` accepts the files, not that
its results still match GitHub's. It starts no VM.
Changing the Ubuntu file to `timeout-minutes: 6`, or to `uname -a` in place of `uname -m`, made it fail then. #255
later removed the command check, so the `uname -a` change is now accepted.

## GitHub and `wsr run` comparison, general scripts and a missing command — December 30, 2026

`example-vm-scripts.yml` (blob `9d2d30f1dd278d2288c79ea4e088f2fbb4288427`) and `example-vm-missing.yml` (blob
`dd22f3a856ecc50756e8468f72eda8b28c01f21d`) ran, unchanged, at revision `4bcfeea2c4717c8f54e36f04fa02ff47b9bbf973` (PR #259)
on GitHub by manual dispatch and in WSR. Same GitHub image (`ubuntu-24.04-arm` version 20261213.212.1) and shell
(`/usr/bin/sh -e {0}`); WSR was a debug build of that revision on one Apple silicon Mac (macOS 27.3.1).

| | [example-vm-scripts.yml](../.github/workflows/example-vm-scripts.yml) | [example-vm-missing.yml](../.github/workflows/example-vm-missing.yml) |
| --- | --- | --- |
| GitHub run | [Success](https://github.com/ectorial/wsr/actions/runs/52709889568) | [Failure, as intended](https://github.com/ectorial/wsr/actions/runs/52709893579) |
| Job result | GitHub: success, both steps. WSR: exit 0, stderr only the experimental notice | GitHub: failure. WSR: exit 1 |
| Failing step and code (workflow numbering) | None | Both: step 1, exit code 127 |
| Output | Both: `a`, then `wsr-3`; WSR's stdout is exactly `a\nwsr-3\n` | Both: `wsr-missing-command: not found`; WSR has no stdout |

No mismatch was found in these fields. The expected differences:

- dash's line names the script path (GitHub: `/home/runner/work/_temp/<id>.sh: 1:`; WSR: `/script.1: 1:`).
- WSR adds its own 127 hint and `error: wsr run: step 1 exited with code 127`; `wsr` exits 1 for any failed step.
- GitHub merges its streams into one log and numbers "Set up job" step 1.

All 15 `vm_examples` tests passed at that revision. The test `compared_scripts_match_the_recorded_github_reference_runs`
decodes both files with WSR's own plan parser and fails if any step's complete script (blank lines and trailing newline
included) changes, or a step is added, so a new reference run is needed before it is updated; it starts no VM.

This covers three short scripts. It does not establish general GitHub compatibility, Bash defaults, a matching runner
image, timing or isolation.

## GitHub and `wsr run` comparison, Bash steps — December 30, 2026

`example-vm-bash.yml` (blob `4065d19c6b52012626598c1d2cc7b27882803bb0`) ran, unchanged, at revision
`9f2251809a675fa1b868a238d883164ac9374069` (PR #263) on GitHub by manual dispatch and in WSR. WSR was a release build of
that revision on one Apple silicon Mac (macOS 27.3.1).

| | [example-vm-bash.yml](../.github/workflows/example-vm-bash.yml) |
| --- | --- |
| GitHub run | [Success](https://github.com/ectorial/wsr/actions/runs/52770205268): image `ubuntu-24.04-arm` version 20261213.212.1; both steps succeeded |
| Job result | GitHub: success. WSR: exit 0, stderr only the experimental notice |
| Step 1, no `shell:` | GitHub logged `/usr/bin/bash -e {0}`. Both: `two of 3`, `pipefail off` |
| Step 2, `shell: bash` | GitHub logged `/usr/bin/bash --noprofile --norc -e -o pipefail {0}`. Both: `double brackets`, `pipefail on` |

The step output is identical, byte for byte, after removing GitHub's timestamps and command/shell header groups. The test
`compared_scripts_match_the_recorded_github_reference_runs` now also covers this file's scripts.

This covers two short steps that succeed. A failing pipeline under each form was tested only in WSR, and shells set by job
or workflow `defaults` were not compared. It does not establish general GitHub compatibility, a matching runner image,
timing or isolation.

## GitHub and `wsr run` comparison, literal `env` — January 1, 2027

`example-vm-env.yml` (blob `e8c5cceb49fcd88e08b69066411c7342b9ff0b8a`) ran, unchanged, at topic-branch revision
`c6ce7406f517b7bd346f3d0d7e9582fa1bc76103` on GitHub by manual dispatch and in WSR. WSR was a debug build of
that revision on one Apple silicon Mac (macOS 27.3.1).

| | [example-vm-env.yml](../.github/workflows/example-vm-env.yml) |
| --- | --- |
| GitHub run | [Success](https://github.com/ectorial/wsr/actions/runs/53205352995): image `ubuntu-24.04-arm` version 20261213.212.1; all three steps succeeded |
| Job result | GitHub: success. WSR: exit 0, stderr only the experimental notice |
| Step 1, `shell: sh` | Both: `workflow job step []`, then `other case`. The nearest level wins, an empty value stays set, and `level` and `LEVEL` are separate |
| Step 2, `shell: bash` | Both: `true false 3 -7 -999999999999999 -0 999999999999999 1.10 TrUe 0xdeadbeef-build` (`-0` and `1.10` are quoted in the file), then text with quotes, `$`, backticks, a backslash and a newline, unexpanded |
| Step 3, no `shell:` | Both: `job workflow unset`. Values from steps 1 and 2 are gone |

The step output is identical, 162 bytes, after removing GitHub's timestamps and command/shell/`env` header groups.

A [previous version](https://github.com/ectorial/wsr/actions/runs/53199613376) without `false` and the two negative
numbers also matched, at `e5165794f8bbaa55af5dccfbe53975b4f0c68bdb` (PR #272).

The [first run](https://github.com/ectorial/wsr/actions/runs/53198846660) at `86430729cc1657a86ff6a813065133980cd3b9c3`
(PR #271) had `-0` unquoted and did not match: GitHub printed `0`, WSR `-0`. PR #272 made WSR refuse unquoted `-0`.

The test `compared_env_matches_the_recorded_github_reference_run` fails if this file's scripts or any step's merged
values change, so a new reference run is needed before it is updated; it starts no VM.

This covers one file. It does not establish general
GitHub compatibility, a matching runner image, timing or isolation.
