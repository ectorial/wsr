## [Unreleased]

### Fix failure exit and size warning for `wsr run`

- `wsr run FILE --job ID` no longer limits steps to a list of commands. It passes each literal script unchanged
  to the guest, which has only Ubuntu Base's commands and no checkout, network, `sudo` or GitHub variables. A missing
  command normally returns 127, but the step can still succeed, for example in a pipeline. Later steps may run programs that earlier steps created.
- `wsr run FILE --job ID` now also runs Bash steps, resolving each step's shell as GitHub does: the step's `shell`,
  else the job's `defaults.run.shell`, else the workflow's. `sh` runs as before; a declared `bash` runs with `pipefail`;
  a step with no shell runs as Bash without `pipefail`. Other shells are still refused, and the refusal now says
  `sh` or Bash are accepted. `wsr run --dry-run --literal-plan` is unchanged and still accepts only `sh`.
- `wsr run FILE --job ID` and `wsr run --dry-run --literal-plan` now refuse a file with a YAML tag, such as
  `shell: !!map bash`, or with an anchor name defined twice, which could run the wrong step's script. Other
  anchors still work. Both also refuse the escape `\/` in double-quoted text, which GitHub's YAML parser rejects.
- `wsr run FILE --job ID` now accepts literal `env` on steps, jobs and the workflow; the nearest one wins. Values are strings, `true`,
  `false` and whole numbers. Quote other numbers and any value that GitHub would change, such as `-0`, `1.10` or `0x1F`.
  Names and values count towards the 1 MiB script limit, once for each step that gets them.
- `wsr run FILE --job ID` now runs the job in WSR's guest built from Ubuntu Base 24.04.5, instead of BusyBox,
  in a 1 GiB VM. It is not GitHub's runner image. The next run downloads about 30 MB, reusing a cached
  kernel, and caches a 101 MB image; later runs work offline.
  `export -p` now lists `HOME`, `PATH` and `PWD=/home/runner`.
- `wsr run FILE --job ID` now accepts a step line `sleep N`, with N from 0 through 300 seconds.
- `wsr run FILE --job ID` now also accepts these exact step lines: `cat /etc/os-release`, `uname -m`, `id -u`,
  `id -un`, `ls --version` and `getconf GNU_LIBC_VERSION`.
- `wsr run FILE --job ID` now names the job and step of a `run` script that contains
  `${{` or a NUL byte, in any job of the file, and says which, without echoing the script; it used to get the
  whole-file message. For another job it adds `in any job of the file`.
  When the workflow file is otherwise outside the supported shape, it now
  describes that shape and says the rule covers the whole file and refuses permissions other than `{}`, instead of
  blaming the steps and runner. Nothing else changes.
- `wsr inspect` and `wsr run` no longer print the string a YAML type error rejects, which could be a `run` script.
  `run: !!int echo hi` now reports `invalid value: string, expected an integer`, with the same location. These
  errors also leave out a rejected integer too large for 64 bits but not for 128, which could be an `env` value.
- When `wsr inspect` or `wsr run` cannot read a workflow, job or step `env`, a `with`, or a call job's `secrets`, the error
  no longer prints keys from inside its values, which could be private. `env: {PIN: {a: 1, a: 2}}` now reports `env: cannot read the value of "PIN"`
  with its location. A repeated variable is still named.
- `wsr run` with no `--job`, or with several, now exits 1 with `select exactly one job: wsr run FILE --job ID; list a
  file's jobs with wsr inspect FILE` before reading the file. A bare `wsr run` or `wsr run FILE` used to say
  `not implemented yet`.
- A failing `wsr` command now exits 1 when stderr is a closed pipe; it used to panic and exit 101.
- `wsr run FILE --job ID` raises each step's log limit from 4 KiB to 64 KiB each for stdout and stderr.
  If either exceeds 65,536 bytes, WSR prints only earlier steps' logs, names the step and limit, and exits 1.
- `wsr run FILE --job ID` now writes the 500 KB workflow-size warning, once, before the VM starts, instead of
  after the job. If that warning cannot be written (other than to a closed pipe, for example on a full disk),
  no VM starts and the command exits 1. `wsr inspect` and `wsr run --dry-run` are unchanged.
- `wsr run FILE --job ID` now escapes step logs written to an interactive terminal: control, format and other
  unprintable characters appear as Rust's `escape_debug` shows them (ESC as `\u{1b}`) and invalid UTF-8 bytes as
  `\xHH`; LF and tab pass. Stdout and stderr are decided separately. Redirected output is unchanged and still
  untrusted.
- `wsr run FILE --job ID` now exits 1 when a step prints a line that GitHub's runner may read as a workflow command
  (starting with `::` after whitespace, or containing `##[`), even if every step exited 0. WSR does not implement
  workflow commands. Logs still print first; the error names the first step that printed one, not the line.
- `wsr run FILE --job ID` now adds a stderr line after a step exits with code 127: the code often means a command
  was not found, and the guest has Ubuntu Base's packages, not GitHub's runner image.
- The experimental-execution warning now also says the guest has no checkout, network or GitHub variables and only
  Ubuntu Base's commands.
- `wsr status` now reports `execution: experimental; wsr run FILE --job ID runs one job in a VM` on Apple silicon
  builds that embed the VM helper, and `execution: unavailable; needs an Apple silicon macOS build with the VM helper`
  elsewhere. It used to say `unavailable (not implemented yet)` everywhere.
- `wsr run FILE --job ID` now says whether it refused a job for having more than 8 steps or for decoded scripts
  totalling more than 1 MiB (1,048,576 bytes), with the count or total, instead of one message for both.
  The size limit is now documented. The limits are unchanged.
- `wsr run FILE --job ID` now accepts whole-line `#` comments in a job's scripts, such as `# build step`.
- `wsr run FILE --job ID` now accepts the exact line `export -p`, which prints the guest's environment. It lists far
  fewer variables than GitHub sets.
- `wsr run FILE --job ID` now accepts the exact line `while :; do :; done` for testing job time limits.
- `wsr run FILE --job ID` now keeps the logs of finished steps when a signal kills a later step's shell, names that
  step and exits 1.
- `wsr run FILE --job ID` now refuses, before any cache access and with exit 1, a selected job whose script contains
  `GITHUB_` or `RUNNER_` not preceded by an ASCII letter, digit or underscore, or `$CI`, `${CI` or `${#CI` not followed
  by one. The guest sets no GitHub variables, so such a script can expand them empty and succeed with a different
  answer. The error names the job, the step number and `GITHUB_`, `RUNNER_` or `CI`, and says the guest does not set it;
  it does not print the script. It scans bytes, not shell syntax: a comment or `echo` text naming one of these
  variables, accepted before, is now refused. It does not find `printenv CI`, `env | grep` or a name built at run time.
  Other jobs and `--dry-run` are unchanged.

### Bound repeated environment, input and secret values

- `wsr inspect` now refuses a workflow whose `env`, `with` and `secrets` values, repeated through YAML aliases,
  together exceed twice the workflow file size plus 64 KiB, instead of printing them all. A workflow
  with no aliases is never refused, but jobs sharing very large values through aliases can be. This
  limits printed values, not the YAML parser's memory use.
- It also refuses job and step text repeated through aliases past twice the file size plus 64 KiB: `name`,
  `if`, `uses`, `shell`, `working-directory`, `runs-on`, `outputs`, `concurrency`, `environment`,
  `defaults`, `strategy`, `container`, job `permissions` and `timeout-minutes`, `cancel-timeout-minutes` and
  `continue-on-error` expressions. The run script, `needs` and matrix limits also allow the extra
  64 KiB, so jobs can share ordinary scripts, lists and values through aliases. Workflow-level text and
  step `id` are still unbounded.
- The content of `on`, such as branch filters and `workflow_dispatch` input text, has its own bound of the same
  size. `wsr inspect` and `wsr run --dry-run` refuse aliases that expand it past that, reporting them at `on`
  without echoing them. A workflow with no aliases never exceeds this bound.

### Prepare Linux guest files and run one job

- The VM helper now checks its configuration before creating the VM and exits 1, naming the device kinds, if it
  holds any device besides its two serial ports, such as a network, shared-directory or disk device.
- The command restrictions in the entries below no longer apply because of the general-script change above; the variable scan and the step and size limits remain.
- Before guest setup, `wsr run FILE --job ID` now rejects scripts outside the limited
  `true`, `false`, `exit N`, `export -p`, `sleep N` and `echo TEXT` grammar. Offline previews are unchanged.
- `wsr run FILE --job ID` also accepts `echo` with one quoted word, such as `echo "Build done!"`
  or `echo 'Cost: $5'`. Backslashes, `$` and backticks in double quotes, and GitHub workflow
  commands stay refused.
- On Apple silicon Macs, `wsr run FILE --job ID` fetches missing guest files for supported ARM64 shell jobs
  and verifies cached files offline. It stages the kernel and job image in private temporary files
  and tries to remove them on return; cleanup is best effort. Dry runs stay offline. It then boots the job in a disposable VM, passes step
  output through and exits 1 when a step fails, times out or exceeds an output limit. Experimental: not GitHub's
  Ubuntu image, isolation unproven, every job stopped at its `timeout-minutes` (at most 5), otherwise after 5
  minutes. Run only trusted workflows; other hosts stay refused.
- Native Apple silicon builds, including `cargo install`, embed the VM helper, compiled and ad hoc signed with the
  virtualization entitlement at build time, and `wsr run FILE --job ID` stages it with the boot files.
  Builds without it refuse guest setup after the command and host checks, before
  touching the guest cache or network.

### Require Rust 1.87

- The product's minimum Rust version is now 1.87 (was 1.85), so a patched zstd decoder can be used
  later. Private xtask inherits it. Nothing else changes.

### Print one literal step's script

- `wsr run FILE --dry-run --literal-plan --print-script JOB:STEP` writes only that step's decoded
  script to stdout, for example to pipe it to a linter. It is written unescaped after every requested
  check passes, and nothing runs. Rust callers constructing `RunArgs` must set the new `print_script` field.

### Boot the guest smoke without Docker

- `tools/guest-smoke/run.sh prepare` downloads the Kata Containers 4.4.0 ARM64 guest kernel and checks
  pinned SHA-256 digests of the archive and kernel. Boots reuse it offline, recheck it each time and
  never use Docker Desktop. The guest root is now an initramfs that PID 1 remounts read-only.
  This is a developer smoke, not isolation or workflow execution.
- The smoke's child now starts with only stdin, stdout and stderr: the forked child closes every other
  descriptor with Linux `close_range` before exec, and any failure sends no result. A new
  `descriptors` fixture plants a leaked high descriptor and checks that the child cannot see it.
- A new `shell` mode runs a small fixed script with a real Linux `/bin/sh -e` in the guest and checks
  its exact output and exit code. `prepare` now also downloads a pinned Alpine userland for it, and
  skips files it already has. It is separate from `wsr run`.
- A new `workflow` mode runs one fixed step of one committed workflow in the guest, using the script
  `wsr run --print-script` extracts, and checks its exact output and exit code. It accepts no other
  workflow, job or step, and runs no whole job. It is separate from `wsr run`.
- New `job` modes run every step of one fixed committed job in order in one guest boot, stop at the first
  failing step and check the exact results. Steps share no workspace, environment or outputs, and
  processes a step leaves running are not stopped. They are separate from `wsr run`.

### Append job scripts to a guest image

- `wsr_sandbox::append_job_scripts` appends 1 to 8 scripts, at most 1 MiB in total, to an in-memory
  initramfs. `wsr run FILE --job ID` appends the selected steps in order to the verified image,
  which is not saved.

### Ship a pinned guest PID 1

- `wsr_sandbox::guest_init` returns a prebuilt static ARM64 Linux PID 1, pinned by `GUEST_INIT_SHA256`. The
  guest smoke boots it instead of compiling its own, and refuses an altered or missing copy. It has no other
  caller.
- The guest smoke now names the output bound when the limit kills the shell itself.

### Build the base guest image

- `wsr_sandbox::base_image` builds a deterministic in-memory initramfs from BusyBox, its musl loader and the
  pinned PID 1. The caller verifies the inputs.

### Load a pinned guest file

- `wsr_sandbox::read_pinned_file` returns a regular file's bytes only if their SHA-256 matches a pin and they
  fit a limit. It downloads nothing.

### Read members of a tar archive

- `wsr_sandbox::read_tar_members` returns named regular files from an uncompressed tar stream within size limits.
  It does not decompress or download.

### Read members of a gzip tar archive

- `wsr_sandbox::read_tar_gz_members` does the same for a gzip archive in memory, and refuses a truncated stream
  or a wrong checksum. It downloads nothing.

### Build the base image from the pinned archive

- `wsr_sandbox::base_image_from_archive` builds the base image from a local copy of the pinned Alpine archive and
  returns it only if it matches `BASE_IMAGE_SHA256`.

### Read the guest kernel from the pinned archive

- `wsr_sandbox::kernel_from_archive` returns the guest kernel from a local copy of the pinned Kata Containers
  archive only if it matches `KERNEL_SHA256`.

### Store prepared guest files

- `wsr_sandbox::store_guest_asset` writes bytes into a given directory as `sha256-<hex>`, through a temporary
  file and a rename, private to the user on Unix.
- `wsr_sandbox::load_prepared_guest` loads the kernel and base image back only if both match their pins, and tells
  a guest that was never prepared from a damaged one. `PinnedFileError` has a new `Missing` variant for this.
- `wsr_sandbox::ensure_guest` automatically downloads and verifies missing files and reuses cached
  files offline.

### Bound the VM helper's lifetime

- `wsr_sandbox::supervise_helper` starts the VM helper with stdin closed and waits up to a deadline. A status
  first seen at or after it returns none, so a timeout never reads as success; a running helper is killed and
  reaped. A failed kill returns an error and may leave the helper running.
- `wsr_sandbox::BootFiles::run_helper` launches the staged helper for a job with an empty environment under
  that deadline. It returns the raw guest results only after the helper exits 0. A missing or oversized result
  file is an error, and other exits and timeouts carry no results. An exit first seen at or after the deadline
  counts as a timeout. `wsr run` calls it to run a job.
- The VM helper now refuses an unreadable kernel or initramfs with exit 1 before configuring a VM.

### Decode a job's guest results

- `wsr_shell::read_guest_job_results` decodes a job's back-to-back guest frames, at most 65,536 bytes per
  stream, stopping at the first nonzero exit. `wsr run` decodes a job's results with it.

### Plan literal steps for arm64 Linux runners

- `wsr run FILE --dry-run --literal-plan --check-linux --linux-arch arm64` accepts jobs that all use
  exactly `runs-on: ubuntu-24.04-arm`. Other runners, including in unselected jobs, are refused.
  The default and x64 subset still require `ubuntu-24.04`. `--check-plan` is refused with
  `--linux-arch arm64` because plan schemas record no architecture. Nothing runs.

## [0.0.4] - 2026-12-18

### Alpha release

Inspect a workflow with `wsr inspect .github/workflows/example-shell.yml` or preview its jobs
with `wsr run .github/workflows/example-shell.yml --dry-run`. Workflow execution and permission
enforcement remain unavailable. The developer VM smoke still needs a Docker Desktop kernel.

### Breaking changes

- `wsr run --format` now accepts only `human` or `gha`. Review scripts relying on stub
  commands, as implemented commands now return meaningful results and errors.
- Rust callers matching `wsr_cli::Cmd` exhaustively must handle new variants.
  `Cmd::Inspect.file` changes from `String` to `PathBuf`. `RunArgs` adds fields and changes
  `file` from `Option<String>` to `Option<PathBuf>` and `format` from `String` to `OutputFormat`.
- `RunArgs` and `DaemonArgs` now derive Clap's `Args` instead of `Parser`. Parse through
  the top-level CLI or embed these arguments in your own parser.

### Run the guest smoke's fixed child without privileges

- The guest smoke's PID 1 now clears supplementary groups, sets every uid and gid to 65534 and sets
  `no_new_privs` before executing its fixed child, sending no frame if any step fails. A new
  credentials fixture verifies this inside the guest, including that regaining root fails. This is
  one developer smoke step, not isolation or workflow execution.

### Require a declared guest exit code

- Add `wsr verify-guest-result --expect-exit CODE`. After the whole frame is validated, a frame
  declaring another code exits 1 with a fixed message and empty stdout; a match prints the unchanged
  report. The verifier checks an unauthenticated declaration and runs nothing. The guest smoke
  now checks the expected codes for its fixed fixtures.

### Boot a fixed guest in an opt-in developer smoke

- Add `tools/guest-smoke`, an ARM64 macOS script that boots one synthetic Linux guest from the
  local Docker Desktop kernel and checks its result frame with `wsr verify-guest-result`. It runs
  no workload and is not a WSR execution backend.
- The guest's PID 1 now runs one fixed static child fixture and reports its real exit code and
  separately captured stdout and stderr, failing closed on exec, capture or overflow errors. A file
  size limit bounds each captured stream, and the smoke now checks an overflowing child.

### Check a captured guest step result

- Add `wsr verify-guest-result` to decode one captured guest result frame from stdin and print only
  its declared exit code and stdout and stderr byte counts; logs are never shown. A valid frame
  exits 0 even when it declares a failure such as 137; invalid frames exit 1 with a fixed message.
  Stdin is read to end of stream with no deadline. The frame is not authenticated; nothing runs.

### Encode one guest step result

- Add an experimental `wsr-shell` writer for the guest step result frame the decoder reads. Logs
  over 1 MiB combined are refused before anything is written; write and flush failures give a fixed
  error, and a partially written frame must be discarded. Nothing in a guest calls it yet.
- On Unix, add a variant that writes the frame to an owned socket and refuses with a timeout
  unless it is fully sent, with its write side shut down for end of stream, by an absolute
  deadline. A receiver that stops reading cannot hold the sender; on any error part or all of the
  frame may already have been sent. Refusal can lag the deadline by OS timer granularity.

### Decode one guest step result

- Add an experimental `wsr-shell` decoder for one Linux guest step result (exit code, separate raw
  stdout and stderr, at most 1 MiB combined). Nothing launches a guest or VM; the CLI is unchanged.
- On Unix, add a variant that reads the result from an owned socket and refuses it unless it is
  complete, including end of stream, by an absolute deadline. Stalled or slowly dripping peers are
  refused; refusal can lag the deadline by OS timer granularity.

### Declare the Linux guest architecture for the runner check

- Add `--linux-arch x64|arm64` to `wsr run FILE --dry-run --check-linux`. With `arm64`, each
  previewed job must ask for `ubuntu-24.04-arm` or `ubuntu-22.04-arm`; with `x64`, one of the
  existing three labels. A label for the other architecture fails. The architecture is what you
  declare: WSR does not detect it, emulate it or check a VM, and nothing runs.

### Count plan jobs per dependency layer

- Add `--layers` to `wsr verify-plan` to print how many jobs of a valid plan are in each dependency
  layer, without job IDs or scripts. It describes declared depth, not runtime concurrency.

### Pin the exact bytes of a checked plan

- Add `--plan-sha256 HEX` to `wsr run FILE --dry-run --literal-plan --check-plan` to require that
  the stdin plan's exact bytes match a SHA-256 pin before decoding. The plan must still equal the
  preview. It checks bytes only, not the plan's origin.

### Limit declared job timeouts in the literal plan

- Add `--max-job-minutes N` to `wsr run FILE --dry-run --literal-plan` to require every selected
  job, including prerequisites, to declare `timeout-minutes` of at most N. It checks declarations
  only; WSR does not enforce timeouts.

### Accept empty permissions in the literal plan

- `wsr run FILE --dry-run --literal-plan` now accepts `permissions: {}` on the workflow and jobs.
  It grants nothing, is not enforced and does not change the preview or `--check-plan`. Null,
  `read-all`, `write-all`, any scope and step `permissions` are still refused.

### Accept list and mapping triggers in the literal plan

- `wsr run FILE --dry-run --literal-plan` now accepts `push`, `workflow_dispatch` or both as a list
  or as a mapping with null or `{}` values, as well as a single event name. Inputs, filters and
  other events are still refused, and no event is simulated.

### Accept display names in the literal plan

- `wsr run FILE --dry-run --literal-plan` now accepts a literal `name` on the workflow, jobs and
  steps. Names are never printed and do not affect `--check-plan`. Null, blank and dynamic names
  and `run-name` are still refused.

### Check an experimental compiler plan

- Run `wsr verify-plan < plan.json` to check the structure of an experimental compiler plan and
  print its job and step counts. It runs no scripts and does not check who produced the plan.
- Add `--check-plan` to `wsr run FILE --dry-run --literal-plan` to require that a compiler plan on
  stdin exactly equals the previewed plan. Jobs with `timeout-minutes` need a `wsr:plan/sh@0.2.0`
  plan because `wsr:plan/sh@0.1.0` cannot represent them. It runs nothing and does not check the plan's origin.
- Accept experimental `wsr:plan/sh@0.2.0` plans in both commands. Each job has a required fourth
  value: `null` or its timeout in whole minutes. Timeouts are compared but never enforced.
- Add `--max-job-minutes N` to `wsr verify-plan` to reject a plan unless every job declares a timeout
  of at most N minutes. Jobs without one fail, including every `wsr:plan/sh@0.1.0` job. It checks
  the declared values only and does not enforce them.

### Check a provider artifact digest

- Add `--compiler-pin FILE` to `wsr verify-provider --compiler-abi` to read the digest from a small
  experimental JSON pin instead of `--sha256`. The pin's provider and version are declarations
  only: they are not authenticated or compared with the artifact.
- Add `--compiler-abi` to `wsr verify-provider --max-bytes N --sha256 HEX` to check an artifact
  against the experimental compiler provider shape with one flag. The shape may change and is not
  a stable contract. It does not check the provider protocol, identity or trust, or run anything.
- Add `--byte-signature` to `wsr verify-provider --require-function` to require that function to
  be synchronous, take exactly one `list<u8>` and return `list<u8>`. It does not check what the
  bytes mean, the provider protocol or trust, and does not run anything.
- Add `--require-function NAME` to `wsr verify-provider --require-interface` to require that
  instance to directly export a function named exactly NAME. It does not check the function's
  signature or run anything.
- Add `--require-interface NAME` to `wsr verify-provider --component` to require a top-level
  Component instance export named exactly NAME. It does not check WIT signatures or run anything.
- Add `--no-imports` to `wsr verify-provider --component` to reject a valid Component that
  declares any top-level import. It does not inspect nested modules or run anything.
- Add `--component` to `wsr verify-provider --max-bytes N --sha256 HEX` to also validate the
  matching bytes as a WebAssembly Component binary. It never loads or runs the Component and
  does not check its WIT interfaces or who published it.
- Limit provider artifact hashing with `wsr verify-provider --max-bytes N --sha256 HEX`.
  Oversized inputs fail even when their first N bytes match the pin.
- Run `wsr verify-provider --sha256 HEX < artifact.wasm` to compare an artifact's SHA-256
  digest with a 64-character lowercase hex pin. It works offline and never loads or runs
  the artifact. A match proves only the digest, not who published the artifact or whether
  it is a valid provider. Mismatches, empty input and malformed pins fail without echoing them.

### Check repository status

- Run `wsr status` to count the workflow files `wsr list` would print and see whether
  `wsr.toml` exists. It reads neither, validates nothing, sets nothing up, and reports
  that execution is unavailable. A symbolic link or non-regular `wsr.toml` is an error.

### List workflow files

- Run `wsr list` to print the `.yml` and `.yaml` files directly in `.github/workflows`, sorted.
  It does not read, validate or run them, and does not follow symbolic links.

### Preview job dependencies

- Run `wsr run .github/workflows/example-shell.yml --dry-run` to list jobs after their
  prerequisites. The preview reads only the specified workflow and never runs its steps.
- Add `--steps` to see the order of commands and actions in each job without displaying
  scripts, action references or inputs.
  A `run` step with a declared shell also shows that shell and whether it comes from the step,
  job defaults or workflow defaults. Shells other than bash, sh, pwsh, powershell, python and
  cmd appear as `custom`.
- Add `--timeouts` to a dry run to list declared job and step timeouts and job cancellation
  timeouts. Missing values stay missing, expressions appear as
  `unevaluated`, and no timeout is enforced.
- Add `--layers` to a dry run to see which jobs have no dependencies on each other and
  how many dependency stages lead to a selected job.
- Add `--max-parallel N` with `--layers` to group jobs into rounds of at most N, assuming
  equal job durations. Jobs keep their dependency order and move into a later round when the
  current one is full. This is a static preview: it predicts no timing, and nothing runs.
- Add `--longest-chain` to trace the longest sequence of prerequisites by job count.
- Ordering, `--layers` and `--longest-chain` now come from one dependency order that
  rejects duplicate job IDs, unknown needs and cycles. Output is unchanged, and nothing runs.
- Add `--job ID` to preview only that job and the jobs it needs. Job IDs are case-sensitive,
  and an unknown ID is an error. Repeat `--job` to preview multiple targets together,
  listing shared prerequisites once.
- Add `--check-linux` to a dry run to confirm each previewed job asks for `ubuntu-latest`,
  `ubuntu-24.04` or `ubuntu-22.04`. Other runners fail with a message naming the job. This
  checks labels only; it does not prove a matching CPU, image or VM, and nothing runs.
- Add `--check-action-pins` to a dry run to require a full 40-character commit SHA on each
  remote action and reusable workflow the previewed jobs use directly. Local and `docker://`
  references are skipped. WSR does not download or verify the referenced code.
- Add `--check-docker-pins` to a dry run to require `@sha256:` and 64 lowercase hexadecimal
  digits on each `docker://` step in the previewed jobs. WSR does not pull, resolve or verify
  images, and does not validate image names.
- Add `--check-shells` to a dry run to require every step of the previewed jobs to be a `run`
  step with a declared `sh` or `bash` shell from the step, job defaults or workflow defaults.
  Other steps fail with a message naming the job and step. No default shell is assumed, the
  shell's availability is not checked, and nothing runs.
- Add `--check-static-graph` to a dry run to fail when a previewed job, or a job it needs, has
  a job or step condition, a matrix, a dynamic strategy or a reusable workflow call. This
  checks the dependency graph only; it does not validate expressions or scripts, does not mean
  the workflow is ready to run, and nothing runs.
- Add `--source-sha256 HEX` to a dry run to fail before parsing unless the workflow file's
  bytes match the SHA-256 pin. Mismatches never echo the source or either digest. A match
  does not cover referenced actions or images and does not mean the workflow is trusted.
- Add `--literal-plan` to a dry run to decode a private plan for an `on: push` workflow of
  `ubuntu-24.04` jobs, each of one or more literal `shell: sh` run steps with optional `needs`.
  It reports the shell and each script's size, per job in dependency order for several jobs,
  without printing scripts; any other shape, including one unsupported step in an unselected
  job, fails with a fixed message and nothing runs.
  The selected jobs' scripts move into an opaque engine plan that refuses empty jobs, invalid
  scripts, duplicate IDs and prerequisites not planned earlier; output is unchanged.
- `--literal-plan` accepts an optional job `timeout-minutes` given as a positive whole number.
  The plan keeps it per job but applies no default and enforces nothing; `--timeouts` lists it.
  Null, quoted, fractional, too-large or expression values and step timeouts are refused.
- `--literal-plan` lets steps omit `shell` when workflow or job `defaults` are exactly
  `{run: {shell: sh}}`. Any other shell or defaults value, even when overridden, and steps
  with no `sh` declared or inherited are refused. Nothing runs.
- `--literal-plan` accepts the exact scalar `on: workflow_dispatch` as well as `on: push`. Lists,
  mappings, inputs and other triggers are refused. No event is simulated and nothing runs.

### Inspect GitHub Actions workflows locally

- Run `wsr inspect <file>` to check supported triggers, job dependencies, runner selectors,
  matrix definitions and steps without running the workflow. See the [supported fields](https://github.com/ectorial/wsr/blob/wsr-v0.0.4/docs/cli/README.md).
- Diagnostics distinguish invalid input from valid syntax WSR cannot inspect yet.
  Inspection does not expand matrices, evaluate expressions or execute scripts.
- Step scripts repeated through YAML aliases beyond twice the workflow's size are reported as
  unsupported without being printed; literal scripts of any size are still inspected.
- Job `needs` lists repeated through YAML aliases beyond twice the workflow's size are reported
  as unsupported without being printed; literal lists and small aliases still work.

## [0.0.3] - 2026-10-07

- Rebuilt WSR as a Rust workspace with shared types and a CLI scaffold. The command
  handlers in this release returned “not yet implemented.” Workflow execution was unavailable.

## [0.0.2] - 2026-04-10

### 🚀 Features

- Scaffold module structure
- *(cli)* Add wsr init and wsr run subcommands with clap

### 🐛 Bug Fixes

- *(ci)* Remove aarch64-pc-windows-msvc from dist targets

### 📚 Documentation

- Add v0.1 implementation checklist
- Add docs/ directory mirroring src module structure
- Reformat docs index table alignment
## [0.0.1] - 2026-04-10

### 📚 Documentation

- Add CONTRIBUTING, SECURITY, CODE_OF_CONDUCT and author metadata
- Reformat CODE_OF_CONDUCT to 100 char line width

### ⚙️ Miscellaneous Tasks

- Cargo new wsr with README, ROADMAP, and ARCHITECTURE
- Initialize cargo-dist with GitHub Actions release workflow
- Add MIT license
- Add package metadata (description, license) to Cargo.toml
- Add git-cliff and cargo-release config with CHANGELOG
- Fix pre-release hook to stage CHANGELOG.md before release commit
