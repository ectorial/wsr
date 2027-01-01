# WSR dogfood workflows

The `example-vm-*` workflows run through `wsr run` on Apple silicon Macs, in a build that embeds
the VM helper. The shell and Python
examples do not run in WSR yet; they are intended to once GHA-to-IR translation and execution
are implemented. Canonical example workflows live in `.github/workflows/` and have **only** a
`workflow_dispatch` trigger, for manual runs on GitHub with the same files. No copied
local-only workflow or catalog registration is required.

| Workflow | Behavior | Current local reference |
| --- | --- | --- |
| [example-shell.yml](../.github/workflows/example-shell.yml) | One shell step with controlled pass/failure; no checkout or setup actions | `cargo test -p wsr-gha --test workflow_examples --locked` |
| [example-python.yml](../.github/workflows/example-python.yml) | Checkout, Python setup, and a controlled unittest pass/failure | `cargo test -p wsr --test corpus --locked`; [Python guide](python-basic/README.md) |
| [example-vm-pass.yml](../.github/workflows/example-vm-pass.yml) | Two shell steps that pass, on `ubuntu-24.04-arm` | `cargo test -p wsr --test vm_examples -- --ignored` (Apple silicon; boots a real VM) |
| [example-vm-ubuntu.yml](../.github/workflows/example-vm-ubuntu.yml) | Two shell steps that print the guest's OS release, CPU, user, GNU `ls` version and glibc version | Same as above |
| [example-vm-fail.yml](../.github/workflows/example-vm-fail.yml) | The second of three shell steps exits 29, so the third must not run | Same as above |
| [example-vm-scripts.yml](../.github/workflows/example-vm-scripts.yml) | Two shell steps: a `sort \| head` pipeline and a variable with arithmetic | Same as above |
| [example-vm-missing.yml](../.github/workflows/example-vm-missing.yml) | One step runs a command that does not exist and fails with 127 on purpose | Same as above |
| [example-vm-bash.yml](../.github/workflows/example-vm-bash.yml) | Two Bash steps, with no `shell:` and with `shell: bash`, printing whether `pipefail` is on | Same as above |
| [example-vm-env.yml](../.github/workflows/example-vm-env.yml) | Three steps printing `env` values set by the workflow, job and step | Same as above |

The VM examples take no inputs and use only what `wsr run FILE --job steps` supports, so the same
unchanged files run on GitHub and in WSR. See the comparisons for
[pass and fail](../tests/reference-runs.md#github-and-wsr-run-comparison--december-23-2026),
[fail with exit 29](../tests/reference-runs.md#github-and-wsr-run-comparison-exit-29--december-27-2026),
[Ubuntu](../tests/reference-runs.md#github-and-wsr-run-comparison-ubuntu-example--december-29-2026),
[general scripts and a missing command](../tests/reference-runs.md#github-and-wsr-run-comparison-general-scripts-and-a-missing-command--december-30-2026) and
[literal `env`](../tests/reference-runs.md#github-and-wsr-run-comparison-literal-env--january-1-2027).

The first two accept `mode=pass` or `mode=fail`. A native fail-mode run must conclude failed
because of the controlled workload error, not setup problems. The shell failure
prints `controlled WSR shell failure` and exits 1; pass prints
`WSR shell example passed` and exits 0. No example publishes, deploys or needs secrets.

On GitHub, open Actions, select the example workflow and use **Run workflow**,
choosing a mode for the first two. Record the revision, inputs and run link in
[reference-runs.md](../tests/reference-runs.md) when using a run as evidence.

The Rust workflow guard checks every `example-*.yml`/`example-*.yaml` file for manual-only
triggers and nonempty jobs. Its shell test runs the actual YAML script with an explicitly
bound native environment variable. This is a native reference, not expression evaluation,
GHA-to-IR translation, WSR execution, or sandbox qualification.

Add examples with a useful behavior and explicit expected outcomes. Grow job dependencies,
outputs, matrices, artifacts and services one behavior at a time as needed. Test translation
through the real translator when it exists, then execution through the real WSR CLI/engine
when supported; see [Testing WSR](../tests/README.md). Keep ordinary CI independent of the
manual payloads so examples cannot recursively run the entire WSR suite.
