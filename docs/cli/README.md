# CLI

<!-- {% raw %} -->

```mermaid
flowchart LR
    U[Invocation] --> C[Configuration and pins]
    C --> E[Local engine]
    E --> R[Progress or actionable diagnostic]
```

## Current scaffold

[Typed argument definitions](../../crates/wsr-cli/src/lib.rs) use clap;
[dispatch](../../crates/wsr/src/commands/mod.rs) selects eleven handlers: `init`, `run`, `daemon`,
`list`, `inspect`, `cache`, `hook`, `status`, `verify-plan`, `verify-guest-result`, and `verify-provider`. These cover fourteen operational leaf paths,
including `cache list/verify/purge` and `hook install/remove`.

Seven placeholder leaves write `error: wsr <command>: not implemented yet` followed by a newline
to stderr, leave stdout empty, and exit with code 1. The command name includes the nested
leaf, such as `wsr cache verify`. Those placeholders open no workflow file and initialize no configuration, hook, cache,
service, provider, or execution backend.
Without `--dry-run`, `run` needs exactly one `--job`; see [Guest commands](#guest-commands).
`inspect` instead implements the bounded source-inspection contract below.

`wsr list` prints `.github/workflows/<name>` for each regular file directly in the current
directory's `.github/workflows` whose extension is exactly `yml` or `yaml`, one per line in byte
order. It does not recurse, read files or follow symbolic links: a symlinked `.github` or
`workflows` directory fails, and symlinked or non-regular entries are skipped. A missing or empty
directory prints nothing and exits 0. A non-directory path, read error or non-UTF-8 matching name
fails with exit 1 before any stdout. Unprintable characters in names are escaped as in `inspect`.

`wsr status` reports the current directory without reading workflow or configuration contents:

```text
workflow candidates: 2 in .github/workflows
wsr.toml: present
validation: none; workflow and config contents are not read, nothing is bootstrapped
execution: experimental; wsr run FILE --job ID runs one job in a VM
```

Without the VM helper, or off Apple silicon macOS, the last line is `execution: unavailable; needs an Apple silicon macOS
build with the VM helper`. It reflects only this build and does not touch the guest cache or network.

The count uses the same discovery as `wsr list`, and its errors fail identically but are
prefixed `wsr status:`. `wsr.toml` is `present` only as a regular file and `missing` when absent;
it is inspected with `symlink_metadata`, so a symbolic link or other non-regular entry fails with
exit 1 before any stdout. Presence does not mean the file is valid, and nothing is created.

`wsr verify-provider --sha256 HEX < artifact.wasm` is an offline Gate 1b building block (D-035).
It streams stdin through SHA-256 with a fixed-size buffer and compares the result with the pin.
On a match it prints `sha256: matches pin` and a scope line, then exits 0. It checks the byte
digest only: the artifact is never loaded, parsed or executed, nothing is downloaded or pinned,
and authenticity, identity, protocol and Component validity are not checked. A pin other than 64
lowercase hexadecimal characters, empty stdin, a mismatch or a read error exits 1 before any
stdout. Diagnostics never echo the pin, the computed digest or the input. The only pin file is the
experimental, explicitly passed `--compiler-pin` below; D-010 bootstrap and D-023 lock files remain unimplemented.

Add `--max-bytes N` to reject oversized artifacts before comparing the digest. N must be a
positive 64-bit unsigned integer (usage error, exit 2 otherwise). An exact fit requires EOF.
The verifier probes one more byte and exits 1 with empty stdout on excess input, even if the
prefix matches. This bounds hashing, not time spent waiting for input. The default has no
configured limit.

Add `--component` (which requires `--max-bytes N`) to validate the same bounded bytes as a
WebAssembly Component binary with wasmparser, only after the digest matches. The bytes are kept
in memory that grows with the input, never preallocated from N. Bounds, empty input and digest
failures take precedence. An unrecognized header or core module exits 1 with `input is not a WebAssembly Component`;
any other validation failure exits 1 with `WebAssembly Component validation failed`, without
parser details. Success prints a `component:` line. The artifact is still not loaded,
instantiated or executed, and WIT interfaces, authenticity, identity and protocol are not checked.

Add `--no-imports` (which requires `--component`) to reject a valid Component that declares any
top-level import, after digest, bounds and Component validation succeed. It exits 1 with
`Component has top-level imports` and never echoes import names. Imports inside nested modules or
components are not inspected separately. Success adds an `imports:` line. This is not a sandbox
or safety guarantee; nothing is executed.

Add `--require-interface NAME` (which requires `--component`) to require, after the checks above,
a top-level Component instance export whose name equals NAME exactly: case-sensitive, including
any `@version`. A missing name or an export of another kind exits 1 with
`Component does not export the required interface instance`, without echoing NAME. Success adds
an `interface:` line. The instance's WIT signatures, trust and protocol are not checked.

Add `--require-function NAME` (which requires `--require-interface`) to require, after the checks
above, that the selected instance directly exports a function whose name equals NAME exactly and
case-sensitively. A missing name, an export of another kind, or a function found only at the top
level, in another instance or in a nested instance exits 1 with
`required interface instance does not export the required function`, without echoing NAME.
Success adds a `function:` line. The function is never called and its signature is not checked.

Add `--byte-signature` (which requires `--require-function`) to require, after the checks above,
that the function is synchronous, has exactly one `list<u8>` parameter with any label, and returns
`list<u8>`. Any other signature exits 1 with
`required function is not a synchronous function from one list<u8> to list<u8>`, without echoing
names or the actual types. Success adds a `signature:` line. This reads validated types only: the
function is never called, and the byte payload schema, provider protocol and trust are not checked.

Use `--compiler-abi` (which requires `--max-bytes N`) as a preset for `--component --no-imports
--require-interface wsr:provider/compiler@0.1.0 --require-function compile --byte-signature`.
The checks, their order, diagnostics and success output are the same as with those flags. Combining
it with any of them is a usage error (exit 2). This shape is experimental and may change: it is not
a public or stable provider contract. A match says nothing about protocol, identity or trust, and
the artifact is never loaded, instantiated or executed.

With `--compiler-abi`, `--compiler-pin FILE` replaces `--sha256` (exactly one is required) with an
experimental JSON pin, which a repository can commit:

```json
{"provider": "wsr-gha", "version": "0.0.3", "protocol": "wsr:provider/compiler@0.1.0", "sha256": "HEX"}
```

All four fields are required; unknown or duplicate ones are rejected. `provider` and `protocol` must
equal the values above, `version` must be `X.Y.Z` (32-bit numbers, no leading zeros) and `sha256`
64 lowercase hexadecimal characters. FILE must be a regular file, not a symlink, of at most 4096
bytes. Violations exit 1 with fixed messages, before stdin is read. `provider` and `version` only
declare what the author intended: they are not authenticated, inferred from the artifact or compared
with it. The digest and compiler shape checks still verify the exact bytes. WSR never searches for a
pin file. Success adds a `pin:` line.

`wsr verify-plan < plan.json` checks untrusted compiler output offline. It accepts
one JSON value of at most 1 MiB (1048576 bytes, including whitespace):

```json
["wsr:plan/sh@0.1.0", [["build", [], ["echo ok"]]]]
```

Each job is its ID, prerequisites and one or more ordered `sh` scripts. `wsr:plan/sh@0.2.0` jobs
also require a fourth value, either `null` or the timeout in whole minutes from 1 to 4294967295:

```json
["wsr:plan/sh@0.2.0", [["build", [], ["echo ok"], 5], ["test", ["build"], ["echo ok"], null]]]
```

Timeouts are neither defaulted nor enforced. Other versions are refused. Unique IDs match
`[A-Za-z_][A-Za-z0-9_-]*`, prerequisites name earlier jobs, and every script is nonblank without NUL
or `${{`. Success prints job and step counts and limits. Violations exit 1 without echoing input.
Nothing is executed or granted, no provider is loaded, and origin, script syntax and safety are not
checked. The format is experimental and may change.

Add `--max-job-minutes N`, a whole number from 1 to 4294967295, to also require every job to declare
a timeout of at most N minutes:

```console
wsr verify-plan --max-job-minutes 30 < plan.json
```

The limit applies after the checks above. A longer timeout or `null` in any job fails with exit 1,
empty stdout and one fixed message that names no job. Every `wsr:plan/sh@0.1.0` plan fails because
that format cannot declare timeouts. Success adds a `timeout policy:` line. This checks what the
plan declares; WSR does not enforce the timeouts or limit how long a job runs. Without the flag,
output is unchanged. `wsr run --literal-plan` accepts the same limit for its selected jobs.

Add `--layers` to also print `layer N jobs: COUNT` lines for a valid plan, in ascending layer order.
Layer 1 counts jobs without prerequisites, including later ones; every other job counts one layer
after its deepest prerequisite, and repeated prerequisites change nothing. No job ID or script is
printed. Counts follow validation and any `--max-job-minutes` check, so a refusal prints nothing to
stdout. Layers describe declared dependency depth, not runtime concurrency; nothing is executed.

`wsr verify-guest-result < result.bin` decodes one captured, experimental binary guest step result
offline with the [wsr-shell](../../crates/wsr-shell/src/lib.rs) decoder (format in its rustdoc).
Stdin is read until end of stream with no deadline, so pass a finite file or pipe. Combined logs may
total at most 1 MiB (1048576 bytes). By default, a valid frame exits 0 whatever exit code it declares, including
137, and prints only that code, separate stdout and stderr byte counts, the limits and a scope line;
logs are never shown. With `--expect-exit CODE` (0 to 255), the whole frame is validated first; a
valid frame declaring another code then exits 1 with a fixed message, no echo and empty stdout,
while a match prints the unchanged report. This compares a declaration only. Unknown formats,
truncation, trailing bytes and oversized logs exit 1 with a fixed message that never echoes input
and empty stdout. Invalid arguments are usage errors (exit 2). The
frame is untrusted and unauthenticated: nothing is executed and no guest is launched.

Help and root version reporting exit with code 0 and write to stdout. Invalid syntax, omitted
required arguments, and bare `wsr`, `wsr cache`, or `wsr hook` exit with code 2 and write Clap
diagnostics or usage/help to stderr.

`run` defines an optional file and `--event`, `--dry-run`, `--job`, `--layers`, `--max-parallel`, `--steps`, `--timeouts`, `--longest-chain`, `--check-linux`, `--linux-arch`, `--check-action-pins`, `--check-docker-pins`, `--check-shells`, `--check-static-graph`, `--source-sha256`, `--literal-plan`, `--check-plan`, `--plan-sha256`, `--max-job-minutes`, `--print-script`, `--verbose`, `--yes`, and `--format`.
Workflow paths are `PathBuf` values, and `--format` accepts only `human` (default) or `gha`.
#### Guest commands

On Apple silicon macOS, use `wsr run FILE --job simple` with a workflow like this for automatic setup.

```yaml
on: push
jobs:
  simple:
    runs-on: ubuntu-24.04-arm
    steps:
      - shell: sh
        run: echo hello
```

`wsr run` without `--dry-run` needs exactly one `--job ID`. With none or several it exits 1 before reading the file,
prints nothing on stdout, and writes `error: wsr run: select exactly one job: wsr run FILE --job ID; list a file's
jobs with wsr inspect FILE`.

Select one independent job with up to eight literal `sh` or Bash steps. WSR does not check which commands a script uses. It
passes each selected script unchanged to the guest, including a script of only comments. Each step's shell is
resolved as on GitHub: the step's `shell`, else the job's `defaults.run.shell`, else the workflow's. `sh` runs as
`sh -e`; a declared `bash` as `bash --noprofile --norc -e -o pipefail`; with no shell declared anywhere, as `bash -e`
without `pipefail`. Any other shell (`pwsh`, `python`, a custom template, `BASH`, null or an expression) anywhere in
the file refuses the whole file, even where a nearer `sh` or `bash` overrides it, and `defaults` stay exactly
`{run: {shell: sh}}` or `{run: {shell: bash}}`. Bash's own messages and `$0` name `/bash.N`, not GitHub's temporary
path. The workflow, a job or a step may set literal `env`, which can replace `PATH` or `HOME`. For the same name, compared with
exact case, the step's value wins, then the job's, then the workflow's. An `sh` step with any variables has `$0` `/sh.N`. Names use ASCII letters, digits and `_` (quote a boolean or null, such as `true` or `Null`), do not start with a digit, `GITHUB_` or
`RUNNER_`, and must differ by more than case within one `env`. Values are strings, `true`, `false` or whole numbers of up to 15 digits. Quote any
other number, such as `1.5`, and any value that GitHub would change, such as `-0`, `010`, `0x1F` or `True`. WSR also refuses the quoted form of these, as a name or a value, if the
file has the same text unquoted elsewhere. Null values, `${{` and NUL bytes are always refused. An unsupported `env` anywhere in the file
refuses the whole file. Linux cannot start a step with a `NAME=value` over 131,071 bytes. A Bash example and an `env` example [matched GitHub](../../tests/reference-runs.md). The guest has only
Ubuntu Base's commands and no checkout, network, `sudo` or GitHub variables. A missing command normally returns 127,
but the step can still succeed, for example in a pipeline. Programs that a step creates or copies may run in later steps, as UID 1001 in the guest.
A YAML tag such as `!!str` anywhere in the file also refuses it, as does defining the same anchor name twice; WSR could
read either differently from GitHub. Other anchors and aliases work. The escape `\/` in double-quoted text, such as
`"a\/b"`, is refused too, because GitHub's YAML parser rejects it; write `/`. `--dry-run --literal-plan` has the same three rules, but still refuses any `env`.
A refusal for a `run` script with `${{`, a NUL byte or a GitHub variable (below) names the job and the 1-based step. A refusal of a
`run` value that is a string never prints that string. Errors about anything else, such as a `run` value that is not a string,
an unknown shell or a bad step `id`, can print what the file holds there, even if it repeats a script.
A run script with `${{` or a NUL byte anywhere in the file, even in an unselected job, is refused the same way, naming
the first such job in ID order and its lowest such step, and saying which of the two it contains. For a job other than
the selected one it ends `, which is not supported in any job of the file`. If any other part of
the workflow file is outside the supported shape, the whole file is refused, not only the selected job.
Inspection runs first and reports its own error, which may name the field, such as a blank `run`. If the file
passes inspection but is still outside the supported shape, the error states that shape, including that permissions
other than `{}` are refused, and does not say which part broke it.
WSR counts the selected job's decoded script text and each step's `env` names and values, including inherited ones, and 1 MiB (1,048,576 bytes) in total is the most it accepts;
a block scalar's trailing LF counts.
Before cache access, WSR scans every script of the selected job as plain bytes. It refuses
`GITHUB_` or `RUNNER_` not preceded by an ASCII letter, digit or underscore, and `$CI`, `${CI` or `${#CI` not followed by
one. The error names the job, the 1-based step and `GITHUB_`, `RUNNER_` or `CI`, and says the guest does not set it, never
the script. Comments and quoted text count, and so does a `CI` that `env` sets. It does not find `printenv CI`, `[[ -v CI ]]`, `env | grep` or a name built at run time. Other jobs
and previews are not scanned.

After validation, WSR uses system curl to fetch missing Kata (38,348,343 bytes) and Ubuntu Base 24.04.5
(29,936,675 bytes) archives and verifies the archives and derived files. It stores the kernel (18,883,072 bytes)
and the Ubuntu image (101,299,064 bytes) under
`~/Library/Application Support/wsr/guest`. A retry reuses verified files offline and refuses damaged files.
The verified base image stays in the persistent cache. WSR appends its Ubuntu PID 1 and only the selected job's scripts in step order
to it; that assembled job image is never cached and is staged with the kernel and VM helper in a private temporary directory;
cleanup is best effort. Before booting it in a
disposable 1 GiB VM, WSR warns on stderr that execution is experimental, isolation is unproven and the guest is WSR's Ubuntu
Base 24.04.5 on a pinned kernel, not GitHub's runner image, and that the guest has no checkout, network or GitHub
variables and only Ubuntu Base's commands. If the workflow file exceeds GitHub's 500 KB limit, the size warning described
for `inspect` follows it, once, before the VM starts. If either warning cannot be written (other than to a closed
pipe), no VM starts and `wsr` exits 1.
Step stdout and stderr are written in step order. A redirected stream (file or pipe) gets the step's bytes unchanged;
treat them as untrusted. On a stream that is an interactive terminal, decided separately for stdout and stderr, WSR
passes LF, tab and printable characters of valid UTF-8, shows every other character as Rust's `escape_debug` does
(ESC as `\u{1b}`, CR as `\r`, and also combining marks such as U+0301 and format characters such as U+202E) and each
invalid byte as `\xHH`. This applies to step output only. WSR's own messages, prefixed `warning: wsr run:`
or `error: wsr run:`, go only to stderr. A failing step stops the job, stderr names the 1-based step and its code, and `wsr` exits 1.
For code 127, stderr also says that the code often means a command was not found and that the guest has Ubuntu
Base's packages, not GitHub's runner image; WSR does not check the cause. The hint starts on a new line, except when
the failing step wrote no stderr and the stderr written before it ends without a newline; then it follows that text.
WSR does not implement GitHub's workflow commands. After printing all returned logs, WSR checks the raw bytes of each
step's stdout and stderr, after one leading UTF-8 BOM, split at CR and LF and decoded lossily. A line that starts
with `::` after Unicode whitespace, or contains `##[`, makes `wsr` exit 1 naming the first step that printed one,
without echoing the line, even if every step exited 0. The check is conservative: it also flags ordinary text
that looks like a marker. If a step also failed or was stopped, the one error names both.
A timeout (`timeout-minutes`, otherwise 5 minutes), a helper failure or unusable
results exit 1 with a reason and no step output. Each step can write up to 65,536 bytes (64 KiB) to stdout
and another 65,536 to stderr. If either stream exceeds its limit, WSR stops the job, prints only earlier steps'
logs, names the step and limit on stderr, and exits 1. The helper's 256 KiB console log or about 1 MiB result
bound is reported by name. Output lost other than to a closed pipe also exits 1.
Dry runs stay offline.

Use `wsr run .github/workflows/example-shell.yml --dry-run` for a static dependency preview.
Jobs appear after their prerequisites. Initially ready jobs enter the queue in identifier order.
Each completed listing appends newly ready dependents in identifier order. Declared `needs`
retain order and repetitions. This is not a schedule. Each job flags unevaluated job or step conditions,
whole-strategy expressions, matrices and reusable calls. The same source validation and size warning as inspection apply. No repository
configuration, provider bootstrap or execution is involved. Preview requires an explicit file
and rejects `--event`, `--verbose`, `--yes` and `--format gha` before reading it. `--yes` does
not grant access. In previews, `--job ID` limits the output to
the exact, case-sensitive job and its transitive `needs`, in the same order with the same flags.
Repeat the flag to preview several targets together, for example
`wsr run workflow.yml --dry-run --job build --job lint`. Shared prerequisites and duplicate
targets appear once. Selection order does not change dependency order or layer numbers.
The whole workflow is validated first; an unknown ID fails with an escaped diagnostic before stdout. Help text can be inspected with `cargo run -p wsr -- --help`.

Use `wsr run FILE --dry-run --layers` to group jobs by dependency depth. Layer 1 contains
jobs without prerequisites. Each later job appears one layer after its deepest prerequisite.
Jobs in a layer have no dependency on each other. Conditions, concurrency limits and runner
availability can still prevent parallel execution. Combine with `--job ID` to focus on selected
jobs and their prerequisites. Omitting `--layers` preserves the flat preview.

Add `--max-parallel N` (a positive integer; requires `--layers` and `--dry-run`) to pack the
layers into numbered rounds of at most N jobs. Rounds assume every job takes the same time.
Jobs keep the flat preview's FIFO order, and each takes the earliest round after its
prerequisites' rounds that still has room. A spare slot goes to the next ready job, even one from
a deeper layer. Rounds are a static what-if, not a timing, capacity or execution guarantee.
`--longest-chain` and the output without the flag are unchanged.

Use `wsr run FILE --dry-run --steps` to list numbered `run` and `uses` steps under each
selected job and its prerequisites in declaration order. Numbering restarts for each job.
The rows flag unevaluated run expressions and explicit step conditions. They omit scripts,
names, references and inputs. Reusable workflow calls stay unresolved. No steps run.
A `run` step with a declared shell also shows that shell and where it comes from, for example
`(shell bash from job defaults)`. The step's `shell` overrides job `defaults.run.shell`, which
overrides the workflow's. Only `bash`, `sh`, `pwsh`, `powershell`, `python` and `cmd` are shown
by name, normalized to lowercase. Any other shell appears as `custom`. An expression in job defaults
appears as `unevaluated` and does not fall back to the workflow's shell. When nothing declares a
shell, the row stays unchanged; no platform default is assumed and no shell is invoked.

Use `wsr run FILE --dry-run --timeouts` to list explicitly declared `timeout-minutes` for each
selected job and its steps, plus the job's `cancel-timeout-minutes`, after any `--steps` rows.
Step rows carry the step number, such as `step 2 timeout-minutes: 1.5`, even without `--steps`.
A job with neither shows `no declared timeouts`; no GitHub default is inferred. Expressions appear
as `unevaluated` without their text. Nothing is enforced, and no job or step runs.

Use `wsr run FILE --dry-run --longest-chain` to append one longest path by job count.
The path covers only the previewed jobs, including prerequisites selected through `--job`.
Ties use the last job in preview order and the last listed prerequisite in preview order
at each fork. Conditions and matrices remain unevaluated. Job durations are unknown, so
the chain does not predict elapsed time.

Use `wsr run FILE --dry-run --check-linux` as an opt-in static runner-label preflight (D-020).
It requires `--dry-run` (Clap exits 2 otherwise). After whole-workflow validation and any `--job`
selection, every previewed job must declare exactly one scalar literal `runs-on` label:
`ubuntu-latest`, `ubuntu-24.04` or `ubuntu-22.04` (case-sensitive). Label lists, group selectors,
expressions, reusable calls, macOS, Windows and other labels fail with exit 1, empty stdout and a
job-specific diagnostic that never echoes the runner source text. Unselected jobs are not checked.
Success adds a caveat line: the check compares static labels only and guarantees no CPU
architecture, runner image, VM boundary or execution. Omitting the flag preserves the preview.

Add `--linux-arch x64|arm64` to `--check-linux` to declare the target guest architecture (D-035).
It requires both `--check-linux` and `--dry-run`; a missing prerequisite or another value exits 2.
`x64` accepts the same three labels. `arm64` accepts only the exact scalar labels `ubuntu-24.04-arm`
or `ubuntu-22.04-arm`, GitHub's hosted arm64 Linux labels per
[GitHub-hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).
A label for the other architecture fails with `requests arm64 Linux` or `requests x64 Linux`;
other refusals are unchanged. Diagnostics and the success caveat name the selected architecture
and its labels. The architecture is declared, never detected from the host; nothing is emulated,
no VM is checked and nothing runs. Without `--linux-arch`, output and diagnostics are unchanged.

Use `wsr run FILE --dry-run --check-action-pins` as an opt-in static pin check. It requires
`--dry-run` and checks only previewed jobs after `--job` selection. Each direct remote step
`uses` and reusable workflow call must have exactly 40 ASCII hexadecimal characters after a
single `@`. Local `./` (and `.\` for steps) and `docker://` refs are skipped, as are nested
actions and called workflows. A failure exits 1 with empty stdout and names the job and the
1-based step or `call` without echoing the ref. Success adds a scope line. Nothing is fetched or
resolved; a SHA-shaped ref is not proof that the commit exists or is trustworthy.

Use `wsr run FILE --dry-run --check-docker-pins` as the complementary static image-digest check.
It requires `--dry-run` and checks only direct `docker://` step refs of previewed jobs after
`--job` selection. Each must be a nonempty image, a single `@sha256:`, then exactly 64 lowercase
hexadecimal digits. Dynamic expressions are refused by inspection before the check. A failure
exits 1 with empty stdout and names the job and 1-based step without echoing the ref. Success
adds a scope line. Image names, existence and trust are not checked; nothing is pulled.

Use `wsr run FILE --dry-run --check-shells` as an opt-in static shell check. It requires
`--dry-run` and checks only previewed jobs after `--job` selection. Every step must be a `run`
step whose nearest declared shell (step, then job `defaults.run.shell`, then workflow defaults,
as `--steps` shows) is `sh` or `bash`. Absent, custom, unevaluated and other built-in shells,
`uses` steps and reusable calls fail with exit 1, empty stdout and a diagnostic naming the job
and 1-based step without echoing source text. Success adds a scope line. No platform default is
assumed; shell availability, version and behavior are not checked, and nothing runs.

Use `wsr run FILE --dry-run --check-static-graph` to confirm the previewed graph needs no
evaluation. It requires `--dry-run` and checks only previewed jobs after `--job` selection,
including prerequisites. A job condition, any step condition, a matrix, a dynamic strategy or a
reusable workflow call (the default preview's unevaluated markers) fails with exit 1, empty stdout
and a diagnostic naming the job and those markers without echoing source text. Success adds a
scope line. It describes graph shape only, not execution readiness; expressions and scripts are
not validated, and nothing runs.

Use `wsr run FILE --dry-run --source-sha256 HEX` to require that the workflow file's exact bytes
match a SHA-256 pin of 64 lowercase hex digits. It requires `--dry-run`. A malformed pin fails
with exit 1 before the file is read. WSR hashes the bytes it read, before parsing; a mismatch,
including a line-ending change or malformed YAML, fails with exit 1, empty stdout and no source
or digest echo. Success adds a scope line. Referenced actions, calls and images are not covered,
and a match is not proof of authorship, review or trust.

Use `wsr run FILE --dry-run --literal-plan` to decode a private literal-step plan from the same
bytes after ordinary inspection succeeds. It requires `--dry-run` and accepts only
unconfigured `push` and `workflow_dispatch` triggers, one or both in either order: a scalar, a
nonempty list without repeats or a nonempty mapping whose values are null or `{}`. Inputs, filters
and other events are refused, the accepted form does not change the output, no event is simulated
and dry runs still reject `--event`. It also requires
jobs with `runs-on: ubuntu-24.04` by default, optional `needs` (one ID or a list, already validated by
inspection), optional job `timeout-minutes` as a positive integer that fits in u32 (not null,
quoted, fractional or an expression; step timeouts stay refused) and one or more steps, each with
an optional `shell: sh` and a literal `run` script (no `${{`, blank text or NUL). Workflow and job
`defaults` are allowed only as exactly `{run: {shell: sh}}`; every step needs `sh` by step or
inherited from either. WSR rejects nulls, other shells and extra fields even when a nearer
`sh` overrides the declaration. Unlike `wsr run FILE --job ID`, it refuses `bash` and steps with no shell. The workflow, jobs and steps may each have a literal display `name`:
a nonblank string without `${{` or NUL. Null, non-string and dynamic names are refused, as is
`run-name`. Accepted names are dropped: they are never printed and do not affect `--check-plan`.
The workflow and jobs may also declare exactly `permissions: {}`. It is dropped: it grants and
enforces nothing, changes neither the preview nor `--check-plan`, and is not checked against any token.
Null, lists, scalars such as `read-all`, any scope and step `permissions` are refused, including in
an unselected job.
`--check-shells` remains optional. The previewed jobs'
scripts then move into
an opaque provider-neutral engine plan holding job IDs, dependencies and owned `sh` scripts in
step order and each job's optional timeout as a duration (no default, nothing enforced), built in the
preview's FIFO order. `--timeouts` still lists the declared values. The engine refuses an empty plan, a job without
steps, a blank or NUL script, a duplicate ID or a prerequisite not planned earlier. For a one-job file, success adds a line with the shell and the script byte count,
or for several steps the step count and numbered byte counts (`1: 16, 2: 8`). For a file with
several jobs, it adds a shell line and one `  ID: 1: 16, 2: 8` line per previewed job in the same
FIFO dependency order as the preview, limited to the `--job` closure when given. The preview never
prints scripts, and nothing runs. Every job is decoded before selection, so an unsupported step or field
in any job, selected or not, rejects the whole plan before output: exit 1, empty stdout and one
fixed message. The plan has no public schema.

With `--check-linux --linux-arch arm64`, `--literal-plan` instead requires exact scalar
`runs-on: ubuntu-24.04-arm` on every job, selected or not; `ubuntu-24.04`, `ubuntu-22.04-arm`,
lists and expressions are refused with the same fixed message naming the arm64 label. Without
`--linux-arch` or with `x64`, the strict `ubuntu-24.04` subset is unchanged. The architecture is
declared, not detected or emulated, and nothing runs. `--check-plan` is refused with
`--linux-arch arm64` before stdin is read, because the plan schemas record no target architecture.

Add `--check-plan` to compare untrusted compiler output with that plan:
`wsr run FILE --dry-run --literal-plan --check-plan < plan.json`. It requires both other flags and
applies the same 1 MiB limit and validation as `wsr verify-plan`. The stdin plan must equal the
previewed jobs, including prerequisites added by `--job`: same FIFO job order, IDs, `needs` order
and repetitions, exact scripts in step order, and exact timeouts. `wsr:plan/sh@0.2.0` carries each
job's `timeout-minutes`, or `null` when undeclared. The `wsr:plan/sh@0.1.0` format has no timeouts,
so it is refused when a previewed job declares one. Any refusal exits 1 with empty stdout and without
echoing scripts or input. Success adds one scope line. A match does not prove who produced the
plan or that its scripts are valid or safe; nothing is executed or granted.

With `--check-plan`, add `--plan-sha256 HEX` to also pin the exact stdin bytes. A malformed pin
(not 64 lowercase hexadecimal characters) exits 1 before the workflow or stdin is read. After the
size limit and before JSON decoding, the SHA-256 of the bytes read must equal the pin; otherwise
the run exits 1 with empty stdout and one fixed message, echoing neither input nor digest. A
matching digest does not replace the comparison: the plan must still equal the preview. Success
adds a `Plan pin:` line. The pin covers exact bytes only, so reformatted JSON is refused, and it is
not proof of origin, review or trust.

With `--dry-run --literal-plan`, add `--max-job-minutes N` (1 to 4294967295) to apply the
`verify-plan` limit to the previewed jobs, including prerequisites added by `--job`: each must
declare `timeout-minutes` of at most N. Unselected jobs are ignored. A longer or missing timeout
exits 1 with empty stdout and one fixed message, before `--check-plan` reads stdin. Success adds a
`Timeout policy:` line; it checks declarations only, and WSR enforces no timeout.

With `--dry-run --literal-plan`, add `--print-script JOB:STEP` to write one step's script to stdout
instead of the preview, for example to pipe it to a linter:
`wsr run FILE --dry-run --literal-plan --print-script build:2`. JOB is an exact, case-sensitive ID and
STEP is the 1-based step number in that job (1 for a single step). Stdout holds only the decoded
script, with no header, escaping or added or removed newline, so raw terminal control bytes can
reach a terminal.
Every requested check, including `--check-plan`, runs first and covers all jobs in the file. A failed
check, unsupported file, absent job or step past the end exits 1 with empty stdout and a message that
does not echo the script or selector. Malformed selectors and combinations with `--job`, `--layers`,
`--max-parallel`, `--steps`, `--timeouts` or `--longest-chain` are usage errors (exit 2). This is the
script as written; it is not executed or shown to behave as on GitHub.

## Static workflow inspection

`cargo run -p wsr -- inspect path/to/workflow.yml` reads only the explicit local UTF-8 YAML
source. The temporary built-in GHA compiler is authorized by D-031. It returns a temporary GHA-derived
source summary (D-033), not executable IR or a signed Component compilation result.

Current supported subset:

- Optional literal workflow `name` and required `on` events (scalar, sequence or mapping); events are
  reported in source order, never evaluated or subscribed to. A workflow without `on` is invalid
  (``missing field `on` ``), as the pinned root schema requires it. See [trigger events](#trigger-events).
- Optional workflow `run-name` source text, reported but never evaluated; see [run names](#unevaluated-run-names).
- A nonempty `jobs` mapping with unique string identifiers, ordered lexicographically in output.
- Job `name`, a nonempty string or string-list `runs-on` requirement, optional static `needs`, and a nonempty ordered `steps` sequence.
- Or a reusable-workflow call job: `uses` with optional `with` and `secrets`, never loaded; see [workflow calls](#reusable-workflow-calls).
- Step `name`, optional explicit `id`, and exactly one nonempty string `run` or `uses`. Scripts are not printed or retained
  in the summary; a script holding `${{` text is reported only as
  `Step 1: run (script has unevaluated expressions; not evaluated)`, before any step name, and is
  never evaluated or executed. Action references are reported verbatim, never resolved, fetched or opened.
  Each script is classified as it is decoded and its text dropped. Scripts whose decoded lengths
  together exceed twice the workflow source size plus 64 KiB (step or job aliases repeating them) are
  unsupported and not echoed; literal scripts are inspected at any size.

Names are optional strings (null is treated as absent). Scalars keep their YAML type: `5` and `"5"`
are different, and the converted text of a number or boolean is never rendered. The pinned reader
converts an unmatched null, boolean or number to a string and validates that string, so a
conversion the schema accepts (a numeric `name`, `run`, `working-directory`, `runs-on` label,
dispatch `description` or choice option, a boolean step `id`, a null `env` or `with` value) is
unsupported (`non-string value is not inspected yet`), while one the schema or the runner rejects (a
numeric `shell`, `uses`, dispatch `type`, `required` or typed `default`, a numeric job ID or step `id`)
stays invalid. See [scalar conversion](../implementation/inspection-scalar-conversion.md).
Display values escape control characters. Each successful report
states that execution compatibility is not assessed; runner names do not establish environment support.

Success exits 0 and writes a deterministic human-readable summary to stdout, with empty stderr except the 500 KB size warning below.
Unreadable/malformed source, invalid supported shapes, unknown fields and expressions in inspected
strings exit 1, leave stdout empty and write a diagnostic to stderr. Diagnostics identify the file;
YAML decoding errors include available line/column information and structural context. A location
follows the parser and may be absent: custom value diagnostics point at the start of the enclosing mapping,
unknown-field diagnostics at the key, and other decoding errors (for example a wrong value type) and YAML syntax
errors keep the parser's own position. Semantic
checks identify a field path (step indices are one-based). Dynamic values are explicitly unevaluated.
Clap invocation errors retain exit code 2. The output is pre-alpha, not a frozen machine protocol.

The source must be a regular file (symlinks are followed); directories, FIFOs and devices such as
`/dev/zero` exit 1 with a `not a regular file` diagnostic and are never read. WSR imposes no size
limit (D-032). When a successfully inspected file exceeds GitHub's documented 500 KB limit, read by WSR
as 512,000 bytes (GitHub does not define the unit), one line is written to stderr before the unchanged report, and the exit code stays 0:
`warning: wsr inspect: ci.yml: 512001 bytes exceeds GitHub's documented 500 KB (512000-byte) workflow
file limit; GitHub would not run this workflow`. A closed stderr does not stop the report. Because workflow content is untrusted, diagnostics are written with control characters
and other unprintable characters escaped (`\n`, `\t` or `\u{…}`), so no raw terminal escape sequence, bidi override or
isolate, or zero-width character reaches stderr (`jobs.b\u{202e}: invalid job identifier 'b\u{202e}'`).
Every character `char::escape_debug` escapes is escaped, including combining marks; quotes and
backslashes stay as written. If stdout is closed early (for example
`wsr inspect big.yml | head -1`), the command stops writing and exits 0 quietly, without a panic.

A key the pinned schema recognizes but WSR does not inspect reads ``unsupported field `services`; this field is
not inspected yet`` (the key is recognized, nothing is claimed about its value); an unknown key keeps the
parser's ``unknown field `x`, expected one of …`` text. Event names and dispatch fields that are invalid read
`unknown event 'x'` and ``unknown field `x` ``. B-20 intentionally changed this presentation; categories and
routes are unchanged ([record](../implementation/inspection-diagnostic-text.md)).

Event configuration other than `workflow_dispatch` inputs, runner-group objects,
service containers and other GHA constructs are rejected explicitly in this first slice.
The rejection is a limit of current inspection support, not a claim that the workflow is invalid GHA.
Broader inspection remains pending.

### Trigger events

Each `on` event prints `Trigger: <event> (not evaluated)` in source order, from a scalar
(`on: workflow_call`), a sequence (`on: [push, workflow_dispatch]`) or a mapping whose
non-dispatch bodies are null or `{}` (`on: {workflow_call: null, push: {}}`). Every event name of the
[pinned workflow schema](https://github.com/actions/languageservices/blob/4043eda158e16579cc5fb1b0b07a4bce2a76f0b5/workflow-parser/src/workflow-v1.0.json)
is accepted; an unknown name is invalid (`on[2]: unknown event 'bogus'`). Other non-empty bodies
(type filters, `workflow_call` inputs, secrets and outputs) and any `schedule` sequence are
unsupported (`on.release: event configuration is not inspected yet`), as is a repeated sequence
entry or an empty sequence or mapping (`on: an empty event list is not inspected yet`). A body on a
null-only event such as `create` (`expected null`), a null `schedule`, other body shapes and `null`
are invalid. No
event is subscribed to, matched or delivered.

### Event filters

`push`, `pull_request` and `pull_request_target` bodies with branch, tag or path filters print the
filters in source order, each as a pattern list (a single string is one pattern), never matched:

```text
Trigger: push (not evaluated)
  Filters (not matched):
    branches: ["main"]
```

Per the pinned schema, `push` takes `branches`, `branches-ignore`, `tags`, `tags-ignore`, `paths` and
`paths-ignore`; the pull request events take the same without the tag filters, plus `types` (B-36), reported in
source order as `types: ["opened", "synchronize"]` and never matched. Each activity type must be one
of the 22 pinned names, matched case-sensitively; `${{` text, numbers, booleans, nulls and
nested values are invalid (``on.pull_request.types[2]: unknown activity type 'Closed'``), and an
empty list is reported as `[]`. Any other key is invalid
(``on.pull_request: unknown field `tags` ``). A pattern must be a non-empty string; filters have no
expression context, so `${{` text is invalid, as are null, nested values and a filter given with its
`-ignore` counterpart (``on.push.branches-ignore: cannot be combined with `branches` ``). Numbers and
booleans, which the pinned reader converts to strings, are unsupported. An empty list is reported as
`[]`.

### Manual-trigger input declarations

`on: workflow_dispatch`, `on: {workflow_dispatch: null}`, an empty dispatch mapping,
and a dispatch mapping with `inputs` are supported, alone or among other events. Null dispatch bodies, absent inputs and empty input mappings
remain distinct in the source summary, though the trigger-only CLI line is the same; inputs print
under the `workflow_dispatch` line.

Inputs display in identifier order, with only explicitly declared description/type/required/default/
options metadata. Types are string, boolean, number, choice and environment; omission is preserved.
Defaults retain string/boolean/number kind and render as `Default: "pass" (not applied)`.
Numbers are rendered from the YAML number value; original numeric lexemes are not retained.
Choices render quoted options in declared order, including repetitions. Text is escaped.
Inspection neither supplies values nor prompts for required inputs, selects environments, applies
defaults or evaluates expressions.

Declarations require unique string identifiers beginning with an ASCII letter/underscore, followed
by letters/digits/underscores/hyphens. Metadata types are strict, except that a null, boolean or number
`description` or choice option and a null `default` of a non-boolean input are valid GHA that is
unsupported here. Other null metadata, unknown fields, duplicate keys and expressions fail before stdout. Choice declarations require
nonempty options; options on other types (including omitted type) fail. Boolean defaults must be
booleans; string/choice/environment defaults must be strings. Omitted type uses the string rule
for validation but is not inserted into the summary. Numeric-type defaults retain any supported
scalar, matching the pinned schema/converter's validation boundary; this does not certify numeric
input compatibility. Choice defaults are not checked for membership in options by this subset.

Diagnostics identify the file and structural route, such as
`on.workflow_dispatch.inputs.mode.options[2]` or `on.workflow_dispatch.inputs.bad id: invalid
input identifier 'bad id'`. Input identifiers repeated ignoring case are invalid, as in the pinned
reader (`on.workflow_dispatch.inputs.MODE: duplicate input identifier 'MODE'; already defined as
'mode'`). YAML duplicate-key/parse errors retain available source context;
semantic checks do not introduce exact source spans. The pinned official schema
and converter references and intentional source-preservation differences are recorded in the
[iteration record](../implementation/inspection-dispatch-inputs.md).

The canonical example workflows inspect (their reports are the dogfood goldens). Their manual
reference runs are not evidence of WSR execution support.

### Workflow descriptions

An optional workflow `description` (B-33) is reported as written on the line after the workflow
name, with control and format characters escaped; empty or whitespace text is kept, and null or
omission adds no line. The pinned `workflow-description` is a plain string with no expression
context, so `${{` text is invalid; a boolean or number is unsupported (B-13); a list or mapping is
invalid. The text is never displayed elsewhere or validated further:

```text
Description: Builds and tests the workspace
```

### Unevaluated run names

An optional workflow `run-name` must be a nonempty string; null, booleans, numbers, lists,
mappings and blank text fail before stdout with a `run-name` diagnostic (a null, boolean or number is unsupported, the rest invalid). Its decoded text is
reported on the line after the workflow name (and description, if any), with control characters escaped:

```text
Run name: Local reference (literal)
Run name: Shell reference — ${{ inputs.mode }} (unevaluated; expression syntax not validated)
```

Text containing a `${{` opening fence is classified as unevaluated and retained whole, including
multiple, multiline or unterminated fences. This is not an expression parser: no syntax is validated,
no context or input is looked up and no default replaces `inputs.mode`. Omission adds no line.
The [pinned workflow schema](https://github.com/actions/languageservices/blob/4043eda158e16579cc5fb1b0b07a4bce2a76f0b5/workflow-parser/src/workflow-v1.0.json)
defines `run-name` as a string with `github`, `inputs` and `vars` contexts; WSR does not bind them.
Other fields keep their literal-only expression rejection.

### Requested permissions

Workflow-level and job-level `permissions` accept the `read-all`/`write-all` shorthands or a
mapping (possibly empty) from a scope in the
[pinned workflow schema](https://github.com/actions/languageservices/blob/4043eda158e16579cc5fb1b0b07a4bce2a76f0b5/workflow-parser/src/workflow-v1.0.json)
to `read`, `write` or `none`; `id-token` and `copilot-requests` take only `write`/`none`,
`models` and `vulnerability-alerts` only `read`/`none`. The workflow request follows the trigger
lines, and a job's request follows its runner and needs lines, with scopes sorted by name:

```text
Permissions: read-all (requested; not granted)
Permissions (requested; not granted):
  contents: read
Permissions: {} (requested; not granted)
```

These are source requests only. Inspection grants no token, does not combine a job's request with
the workflow's or with repository defaults, and does not enforce any permission. Null and other
scalars, sequences, unknown or non-string scopes, levels outside a scope's set and duplicate scopes
fail before stdout (`permissions.secrets: unknown permission scope 'secrets'`,
`jobs.b.permissions.models: expected read or none`). The pinned schema gives `permissions` no
expression context, so `${{` text fails as an unevaluated expression the field does not allow.

### Job timeouts and step shells

A job's `timeout-minutes` and `cancel-timeout-minutes`, and a run step's `shell` are reported as
source data on lines after the job's runner, needs and permissions lines and after the step line:

```text
  Timeout minutes: 5 (not applied)
  Timeout minutes: ${{ inputs.minutes }} (unevaluated; expression syntax not validated; not applied)
  Step 1: run
    Shell: bash (not selected)
```

A timeout must be a finite positive YAML number (a WSR subset rule; the schema sets no minimum), rendered from the number value, or text with a
`${{` fence, which stays unevaluated as for `run-name`. A shell must be a nonempty string on a
`run` step; the [pinned workflow schema](https://github.com/actions/languageservices/blob/4043eda158e16579cc5fb1b0b07a4bce2a76f0b5/workflow-parser/src/workflow-v1.0.json)
gives `shell` no expression context, so `${{` text fails, as does `shell` on a `uses` step.
Literal shell text (here and in `defaults.run`) must be a built-in shell (`bash`, `pwsh`, `python`,
`sh`, `cmd`, `powershell`, any case, as the command before the first space with no arguments) or
contain a `{0}` placeholder, since the runner rejects anything else
(`shell: unknown shell 'perl'; expected bash, pwsh, python, sh, cmd, powershell or a command
containing {0}`). A literal `uses` must be `./path` (or `.\path`), `docker://image` or `owner/repo[/path]@ref`
(`uses: invalid action reference 'actions/checkout'; …`); references are checked for shape only,
and a `$/…` self-repository reference is unsupported.
No timeout is applied and no shell is selected, located or invoked. Job `cancel-timeout-minutes`
follows the same decoder and category rules as `timeout-minutes`, rendering next to it as
`Cancel timeout minutes: 5 (not applied)` (or escaped unevaluated text). It is invalid with job `uses`.
See the [B-34 slice record](../implementation/inspection-cancel-timeout.md).

### Continue-on-error and step timeouts

Job and step `continue-on-error` and step `timeout-minutes` print after the job's timeout and after a
step's condition, each marked `(not applied)`:

```text
  Continue on error: ${{ matrix.experimental }} (unevaluated; expression syntax not validated; not applied)
  Step 1: run
    Continue on error: true (not applied)
    Timeout minutes: 1.5 (not applied)
```

`continue-on-error` takes a boolean or `${{` text (`boolean-strategy-context` and
`step-continue-on-error` have expression contexts); a number, null, the string `'true'` or any other
shape is invalid (`expected a boolean`). A step timeout follows the job timeout rules: a finite
positive number or `${{` text, a non-positive number unsupported, anything else invalid. A failing
job is never tolerated and no step is timed.

### Step environment, action inputs and working directories

Step `env` (any step), `with` (`uses` steps only) and `working-directory` (`run` steps only)
are reported after the step line, with keys sorted and values shown with their YAML type:

```text
  Step 1: uses actions/checkout@…
    With (not passed to any action):
      persist-credentials: false
      python-version: "3.13"
  Step 3: run (…)
    Working directory: examples/python-basic (not resolved)
    Env (not bound):
      WSR_EXAMPLE_MODE: "${{ inputs.mode }}" (unevaluated)
```

Following the [pinned workflow schema](https://github.com/actions/languageservices/blob/4043eda158e16579cc5fb1b0b07a4bce2a76f0b5/workflow-parser/src/workflow-v1.0.json),
values may be strings, numbers or booleans; strings are quoted and escaped, and text with a `${{`
fence is marked unevaluated. An empty mapping renders as `{}`. No variable is bound, no input is
passed to an action, no directory is resolved and no expression is evaluated.

Non-mapping values, empty keys, nested values, keys duplicated ignoring case (as the pinned
parser rejects), `with` on a `run` step, `working-directory` on a `uses` step and blank or
non-string directories fail before stdout (`jobs.b.steps[1].env.A: expected a string, number or
boolean`). A whole-mapping expression, an expression in a key, a number/boolean key or a null value
(the pinned reader converts it to an empty string) is valid GHA that is reported as unsupported. Placement is checked before contents.

Every `env`, `with` and `secrets` mapping in the workflow (workflow, job, step and container `env`;
step `with`; reusable-call `with` and `secrets`) shares one budget of twice the workflow source size plus 64 KiB.
It counts decoded keys and values as matrices do, so printed output can be somewhat larger because
of per-entry formatting. A workflow with no aliases never exceeds it; YAML aliases repeating large
values past it are reported as unsupported (`env, with and secrets values expand beyond twice the
workflow source size plus 64 KiB through YAML aliases; not inspected yet`) without echoing them. This bounds
retained values, not the YAML parser's own memory use.

Other job and step text shares a separate budget of the same size, so
small workflows can share steps or jobs through aliases: job and step `name`, `if`, `uses`, `shell` and
`working-directory`; `runs-on`, `outputs`, `concurrency`, `environment`, `defaults`, `strategy` (except
its `matrix`) and `container` (except its `env`); job `permissions`; and expressions in `timeout-minutes`,
`cancel-timeout-minutes` and `continue-on-error`. Each source node is charged once, so a workflow
without aliases never exceeds it. The budget counts decoded text, so printed output can be larger
because of per-entry formatting; many short repeated entries can print over ten times the budget.
Aliases repeating text past it are reported as unsupported at that field (`job and step text repeated through YAML aliases expands beyond twice the workflow source size
plus 64 KiB; not inspected yet`) without echoing the text. The run script, `needs` and matrix budgets
are separate and the same size. The content of workflow `on` (event filters, `workflow_dispatch` input
text and options) has its own budget of that size too, charged before it is parsed into triggers, so
aliases repeating it past the budget are reported as unsupported at `on` (`on content expands
beyond twice the workflow source size plus 64 KiB through YAML aliases; not inspected yet`) without
echoing it; `wsr run --dry-run` shares this decoder. A workflow without aliases never exceeds this bound. Still
unbounded are workflow-level `name`, `description`, `run-name`, `defaults` and `concurrency` and step
`id`. Workflow-level `permissions` occurs once and is not charged.

### Workflow and job environment and run defaults

Workflow-level and job-level `env` follow the step `env` rules above, including the shared alias budget, and render, unindented or
under the job, as `Env (not bound):`. `defaults.run` at either level accepts only `shell` and
`working-directory` strings and renders as source data; a job's values are never merged with the
workflow's and nothing is applied to any step:

```text
Env (not bound):
  MODE: "${{ inputs.mode }}" (unevaluated)
Run defaults (not applied):
  Shell: bash
  Working directory: src
Job: b
  Runner: linux
  Run defaults (not applied):
    Shell: ${{ matrix.shell }} (unevaluated; expression syntax not validated)
```

`defaults: {}` and `defaults: {run: {}}` both render `Run defaults (not applied): {}`. Following the
pinned schema, workflow and job `env` and job `defaults.run` have expression contexts: an expression
replacing the whole mapping is unsupported, and job `shell`/`working-directory` text with a `${{`
fence (or an expression key) is reported as unevaluated or unsupported. Workflow `defaults.run` and
`defaults` itself have none, so an expression there is invalid (`defaults.run.shell: expression is unevaluated and not allowed in
workflow defaults`). Unknown keys (``defaults.run: unknown field `bogus`, expected `shell` or
`working-directory` ``, routed to the key), non-mappings, null or nested values and empty strings
are invalid. A number or boolean `working-directory`, which the pinned reader converts to a string, is
unsupported; a number or boolean `shell` is invalid because the runner rejects a bare shell that is not
a built-in shell and has no `{0}`. A blank shell is invalid and a blank directory unsupported, as for steps.

### Workflow and job concurrency

Workflow and job `concurrency` print as a block after the level's run defaults:

```text
Concurrency (not applied):
  Group: ci
  Concurrency (not applied):
    Group: ${{ github.ref }} (unevaluated; expression syntax not validated)
    Cancel in progress: true
    Queue: max
```

A string is the group; a mapping takes a required `group`, an optional boolean `cancel-in-progress`
and an optional `queue` of `single` or `max`. Both pinned definitions (`workflow-concurrency`,
`job-concurrency`) have expression contexts, so `${{` text in any value is unevaluated; an
expression key is invalid because the pinned converter requires literal keys. The job string form and `group` must be non-empty: empty text or
null is invalid there, while an empty or null workflow string is unsupported. A number or boolean
group, and blank text, are unsupported. Unknown keys, a missing `group`, a non-boolean
`cancel-in-progress` (including the string `'true'`), another `queue` value and other shapes are
invalid. No group is formed and nothing is queued or cancelled.

### Job outputs

Job `outputs` print by name in sorted order after the job's concurrency and environment, as `Outputs (not resolved):`
lines in the step-input value format (`result: "${{ steps.s.outputs.r }}" (unevaluated)`), or
`Outputs (not resolved): {}`. Values are `string-runner-context` text with an expression context, so
`${{` text is unevaluated; the
[pinned](https://github.com/actions/languageservices/blob/4043eda158e16579cc5fb1b0b07a4bce2a76f0b5/workflow-parser/src/workflow-v1.0.json)
`job-outputs` mapping itself has none, so an expression replacing it or used as a key is invalid
(`jobs.b.outputs: expression is unevaluated and not allowed in job outputs`). Empty, null, number and
boolean keys (the pinned reader rejects raw scalar keys), keys repeated ignoring case, non-mappings
and nested values are invalid; number, boolean and null values, which the pinned reader converts to
strings, are unsupported. No output is
resolved or exposed to `needs`.

### Job environments

A job `environment` prints after its concurrency as a block:

```text
  Environment (not selected; no protection rules evaluated):
    Name: ${{ inputs.target }} (unevaluated; expression syntax not validated)
    URL: https://example.test
    Deployment: false
```

A string is the name; a mapping takes a required `name`, an optional `url` and an optional boolean
`deployment`. The pinned `job-environment` has an expression context, so `${{` text in any value is
unevaluated; an expression key is invalid because the pinned converter requires literal keys.
Empty or blank names and URLs, and number, boolean or null ones (which the pinned reader converts
to strings), are unsupported. Unknown keys, a missing `name`, a non-boolean `deployment` (including
the string `'false'`), nested values and other shapes are invalid. No environment is selected or
created, no protection rule, secret or variable is evaluated, and no URL is opened.

### Job containers

A job `container` prints after its environment as a block. The string form is the image:

```text
  Container (not pulled; not started):
    Image: ${{ matrix.image }} (unevaluated; expression syntax not validated)
    Credentials (not used):
      Username: bot
      Password: set (not shown)
    Env (not bound):
      A: "x"
    Ports (not exposed): [80, "${{ inputs.port }}"] (some unevaluated; expression syntax not validated)
    Volumes (not mounted): ["/data"]
    Options: "--cpus 1" (not passed)
```

The pinned `container` has an expression context that nested values inherit, so `${{` text is
unevaluated in any value. An expression key, a whole `env`, `ports`, `volumes` or `credentials` given
as an expression, and an empty string form (which the runner treats as no container) are unsupported.
Null, boolean and number values are also unsupported, because the pinned reader converts them to
strings. Port and volume entries keep their YAML type. `image`, `username` and `password` must be
nonempty strings; the pinned check is length only, so whitespace is kept as written, and a null value
(converted to an empty string) is invalid. Unknown keys, an empty or null entry and other shapes are
invalid. A YAML decoder error inside a container is reported without the decoder's detail, so a
mis-tagged credential is never quoted. A missing `image`
is invalid, except where an expression elsewhere in the container makes the pinned converter defer
the check, which is unsupported. `container` with `uses` stays invalid. The password is never
printed, even as written. No image is pulled, no registry is contacted, no credential is used, and no
container is created or started. Nothing is bound, exposed or mounted, and no option is passed.

### Reusable-workflow calls

A job with `uses` (the pinned `workflow-job`) prints its reference and declared values instead of a
runner and steps:

```text
Job: check-fmt (format)
  Calls workflow: ./.github/workflows/check-fmt.yml (not loaded; not resolved)
  With (not passed):
    mode: "fast"
  Secrets: inherit (not passed)
```

`uses` must be `./path` or `owner/repo[/path]@ref`, following the pinned `parseFileReference`
(`jobs.b.uses: invalid workflow reference 'octo/repo/w.yml'; …`); it has no expression context, so
`${{` text is invalid, and a `$/` self-repository reference is unsupported. `with` and a `secrets`
mapping render like step `with` (sorted, scalars, `${{` values unevaluated, keys unique ignoring
case); the mappings themselves have no expression context, so an expression in place of either
mapping or in a key is invalid. `secrets` is otherwise only `inherit`. `runs-on`, `steps` and other
keys the pinned `job-factory` has but `workflow-job` lacks are invalid with `uses`
(``jobs.b.runs-on: `runs-on` cannot be combined with `uses` at line 4 column 5``), as are `with` and
`secrets` without it, whatever the key order and before the value is read; `strategy` is retained and rendered "not expanded", including on call jobs. The referenced file is never opened, read or resolved, and no input
or secret is passed.

### Unevaluated job and step conditions

A job or step `if` string is reported as written, bare or `${{ }}`-fenced, after the job's runner
and needs or the step's header line, with `escape_debug` escaping:

```text
Job: b
  Runner: linux
  Condition: github.event_name == \'push\' (not evaluated; expression syntax not validated)
  Step 1: run
    Condition: ${{ failure() }} (not evaluated; expression syntax not validated)
```

The pinned schema's `job-if` and `step-if` are strings that GitHub evaluates as expressions with or
without the fence. Inspection does not parse, validate or evaluate the text (any text is accepted, so
the line says the syntax is not validated), and a condition does not
change which jobs or steps are reported. A number or boolean (which the pinned reader converts to a
string) and a null, empty or blank condition (which GitHub treats as `success()`) are unsupported
(`jobs.b.if: non-string condition is not inspected yet at line 3 column 5`); sequences and mappings
are invalid.

### Literal runner labels

`runs-on` accepts a nonempty scalar string or nonempty list of nonempty strings.
Scalars retain `Runner: ubuntu-latest`; lists render as
`Runner labels: ["self-hosted", "linux", "x64"]`, including quoted/escaped labels.
Source form, order, exact spelling and repetitions are preserved; a one-element list stays a list.
No runner is discovered, selected or provisioned, and labels do not establish platform support.

Null values, nested lists, empty lists and blank members fail before stdout; a number or boolean
(scalar or list entry, converted to a string by the pinned reader) is unsupported rather than invalid.
A runner-selector mapping (B-35) with `group` and/or `labels` is reported as written, and no
runner group is resolved or selected: `Runner group: fleet (not selected)` (or
`(unevaluated; expression syntax not validated; not selected)`), followed by its labels in the
scalar or list form above; `labels: []` renders `Runner labels: []`. Like the pinned converter, a
literal group with more than one `/`, or one `/` without an `org`, `organization`, `ent` or
`enterprise` prefix and a name, is invalid; an expression group is not checked. Unknown keys,
nulls, blank text and nested values are invalid at `jobs.build.runs-on.group` or
`.labels[2]`; numbers and booleans there are unsupported, as is an empty mapping `{}`. `${{` text in a scalar or list label is kept unevaluated and never
selects a runner: `Runner: ${{ matrix.os }} (unevaluated; expression syntax not validated)`, or a
list followed by `(some unevaluated; expression syntax not validated)`. Semantic diagnostics identify `jobs.build.runs-on[2]` for a second label;
decoding errors retain available source context. No normalization or label resolution occurs.

### Explicit step identities

An explicit `steps[].id` is retained in the source summary and displayed as
`Step 1 [compile]: run (Compile sources)` or `Step 2 [upload]: uses owner/action@v1`.
Steps without IDs retain their previous output; inspection never generates an ID or changes step
order. IDs do not resolve outputs or expressions, select steps, or establish runtime identities.

An ID must be a nonempty string of fewer than 100 ASCII identifier characters: a letter or
underscore first, then letters, digits, underscores or hyphens. The `__` prefix is reserved.
Explicit null, number and other non-string values and expressions fail; a boolean `true` or `false`
converts to a valid identifier and is reported as unsupported. Duplicate IDs within one job fail with
both the first and repeated structural step locations; exact spelling is used for comparison.
Case variants and reuse across different jobs are accepted. Semantic diagnostic indices are
one-based. Validation completes before stdout is rendered; existing graph checks remain in force.

### Static dependency inspection

`needs` accepts one literal job identifier or a list of identifiers. Omission and `[]` mean no
edges. A nonempty dependency list renders after the job's runner line as `Needs: build, test`.
Declared dependency order and repetitions are preserved. Job display order remains lexicographic,
not an execution schedule. See the [shared fixture](../../tests/fixtures/inspection/static-needs.yml).

All targets must name jobs in this workflow, using exact identifiers. Forward references, valid
diamonds, repeated edges and disconnected jobs are supported. Unknown targets are checked before
cycle detection. Self-dependencies and longer cycles fail with explicit diagnostics; a downstream
job blocked by a cycle is not reported as a cycle member. Validation uses an explicit traversal
stack rather than recursive calls, including a tested 4,096-job chain.

Malformed types, null, empty identifiers and expressions in `needs` fail before any stdout summary.
`needs` is decoded as a stream, each identifier charged its length (empty 1) against a separate
per-inspection budget of twice the source size plus 64 KiB. Aliases repeating identifiers past it (for example,
one anchored list reused by many jobs) are unsupported and not echoed; literal lists always fit.
Job identifiers are validated before `needs` is resolved, so an invalid identifier is reported
ahead of an unknown dependency. A job identifier follows the step rule: fewer than 100 ASCII
identifier characters (a letter or underscore first, then letters, digits, underscores or hyphens)
with no `__` prefix, checked on the identifier as written (99 characters pass, 100 fail; `_build` and
`a__b` pass, `__build` fails), for runner jobs and call jobs alike. The pinned reader has no such limit
on manual-input identifiers, outputs or call `with`/`secrets` keys, so none is applied there.
A job identifier is also validated before its body is decoded, so a hostile identifier cannot forge
the route of a body diagnostic; when both are wrong, the identifier is the one reported. An expression in a field the pinned schema gives no expression
context (workflow `name`, `on`, job and step identifiers, `needs`, `uses`, manual-input
declarations) is invalid; where the schema allows expressions it is valid GHA that inspection does
not evaluate: job and step `name` and `runs-on` keep the text unevaluated
(`Job: b (${{ matrix.os }}; unevaluated; expression syntax not validated)`, likewise after a step
heading); a `run` script with `${{` text is flagged in its step heading without being printed.
See the
[classification record](../implementation/inspection-classification.md).

### Diagnostic routes

Decoding and semantic diagnostics share one route grammar, `jobs.<id>.<field>[<n>]` with one-based
list indices: `jobs.test.needs[2]: expected a string`, `jobs.b.runs-on[2]: expected a string
label`, `jobs.b.steps[1].id: expected a string`. An unknown key is reported at its enclosing
mapping, whose detail names the key (``jobs.b.steps[1]: unknown field `bogus`, …``). Decoding
errors keep the parser's line/column. Identifiers in diagnostic text are quoted as `'…'` and
escaped once (`jobs.b\u{1}: invalid job identifier 'b\u{1}'`); a duplicate job names its
identifier, and one repeated ignoring case also names the first spelling (`jobs.Build: duplicate
job identifier 'Build'; already defined as 'build'`). Errors raised by the YAML parser or decoder itself (syntax, a scalar where a step
mapping belongs, duplicate keys inside a value, recursion/alias limits) keep the decoder's wording
and zero-based path, but a type error omits the string it rejects (`invalid value: string, expected an integer`) and any integer too large for 64 bits but not for 128. When a workflow, job or step `env`, a `with`, or a call job's `secrets` cannot be
read, the error names the entry, even if a YAML alias supplies its name, or nothing if that is unclear, and withholds the rest (`env: cannot read the value of "PIN"; detail withheld because it may be private`). Its route is one-based, and a syntax error in the same YAML document, or a second document, is reported instead of a withheld error. An unreadable `container` is withheld whole, without naming an entry. Successful static validation does not establish scheduling, conditions,
matrix expansion, skipped-job behavior or workflow execution.

Inspection does not read `wsr.toml`, discover repositories, install providers, execute commands,
fetch tools/actions or mutate repository state. [CLI acceptance tests](../../crates/wsr/tests/inspection.rs)
verify real file handling, deterministic output, ordered steps, diagnostics, and malicious command
and sentinel behavior. This proves source inspection, not security enforcement for future execution.

## Skeleton implementation and verification

[The CLI skeleton plan](../archive/cli-skeleton.md) records the implemented slice, using uv's
argument/application separation as a reference. It retains the existing commands, adds typed
arguments and CLI contract tests, and gives each operational leaf consistent unimplemented
output. The final product interface remains open.

[Parser tests](../../crates/wsr-cli/tests/cli.rs) verify the command graph, options/defaults,
required inputs, format validation, and OS-string paths.
[Executable tests](../../crates/wsr/tests/cli.rs) run every remaining placeholder leaf, check help/version and error
codes, exercise nonexistent paths, and compare repository sentinels before/after invocation.
The smoke contract runs with `cargo xtask test smoke_remaining_operational_subcommands`; complete
standard verification uses `cargo xtask ci`. These checks validate the skeleton, not workflow
execution, isolation, or GitHub Actions compatibility.

## Accepted design and open interface

Local inspection, execution and debugging are independent of GitHub scheduling. Hosted reuse
and reporting are optional integrations; cached inputs enable disconnected execution.
Planned `wsr init` creates root `wsr.toml` for parameters, providers, and invocation defaults,
with GitHub Actions as the primary provider and local execution as the default path. Normal
commands use repository defaults; explicit provider/target options in the CLI proposal override
them. Multiple providers remain supported. See [configuration](../config/README.md) and D-023
in [PLAN.md](../context/decisions.md). These settings and proposed flags are not implemented by the skeleton.

Final command structure, selection, event binding, and output formats are not settled.
A planning-only path must not execute repository commands. Effective permissions and unsupported
requirements must be visible before execution.

`plan` exists in preserved prototype work, not the current command enum. `--allow '*'` is proposed
syntax for an explicit broad-access profile, not an implemented option. There is no `actions`
subcommand. Hooks/daemon behavior is not the primary product commitment.

See [PLAN.md](../context/decisions.md) and [the security model](../security/README.md).

### Job strategies

Job `strategy` is reported as `Strategy (not expanded)` on runner and call jobs. `fail-fast`
and `max-parallel` retain literals or unevaluated expressions; matrix mappings retain variables,
arbitrary nested values, include and exclude as deterministic normalized YAML text with escaped
controls and bidi characters. Whole-matrix expressions are retained unevaluated. YAML comments,
alias syntax and quoting style are not preserved. No matrix expansion, combination, matching or
scheduling occurs, and each source job is reported once. Boolean or number matrix keys are
unsupported at any depth. Matrix keys repeated ignoring case are invalid at the repeated key
(`jobs.a.strategy.matrix.A: duplicate key 'A'; already defined as 'a'`); like the pinned reader,
keys containing `${{` are not compared. Matrices whose decoded nodes together cost more than twice the workflow source size plus 64 KiB (aliases
repeating them) are unsupported and not rendered; a literal matrix is inspected at any size (B-32). See the
[category record](../implementation/inspection-job-strategy.md).

<!-- {% endraw %} -->
