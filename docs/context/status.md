# wsr implementation status

<!-- {% raw %} -->

```mermaid
flowchart LR
    D[Planned contract] --> T[Behavioral test]
    T --> E[Observed evidence]
    E --> C[Completion claim]
```

Product status was checked on October 8, 2026; validation foundation evidence was added on
October 21, 2026; Rust dogfood guards and a native shell reference were added on
October 25, 2026. This file counts implemented
behavior, not design approval. See [PLAN.md](decisions.md) for decisions and [ROADMAP.md](roadmap.md)
for delivery gates.

## Present in the current checkout

Dated entries below that say `wsr run` does not execute jobs, or does not use the Ubuntu guest, describe the state on their dates.
Since #190 (December 22, 2026), `wsr run FILE --job ID` runs one job on Apple silicon builds that embed the helper.
On December 23, 2026, one passing and one failing workflow gave the same results in `wsr run` and on GitHub; see
[the comparison](../../tests/reference-runs.md#github-and-wsr-run-comparison--december-23-2026). The failing file was
re-run with exit 29 on December 27. Nothing broader is claimed.

- [x] Inspection host-boundary hardening: diagnostics escape control and Unicode format (bidi, zero-width) characters before reaching stderr,
  only regular files are read (symlinks followed; FIFOs, devices and directories exit 1), and a closed
  stdout pipe ends quietly instead of panicking. See [CLI contract](../cli/README.md#static-workflow-inspection).
  No input size limit is enforced (D-032); files over GitHub's 500 KB limit get a stderr warning.
- [x] Provisional typed inspection errors in `wsr-gha`: `inspect` failures carry an invalid versus
  valid-but-unsupported category and a source route, classified at detection against the pinned
  schema's keys; CLI diagnostics are unchanged. Not a stable, WIT or protocol contract.
- [x] Step `env`, `with` and `working-directory` in inspection: typed scalar values with
  literal/unevaluated text, sorted keys, step-kind restrictions; never bound, passed or resolved.
  See [step-input contract](../cli/README.md#step-environment-action-inputs-and-working-directories).
  Both canonical example workflows inspect successfully.
- [x] Job and step `if` in inspection: string conditions reported as written (bare or fenced),
  never parsed or evaluated; they do not affect reported jobs or steps. See
  [contract](../cli/README.md#unevaluated-job-and-step-conditions).
- [x] Workflow and job `env` and `defaults.run` in inspection: same value rules as step `env`;
  `shell`/`working-directory` defaults as literal/unevaluated text by schema context; never bound,
  merged or applied. See [contract](../cli/README.md#workflow-and-job-environment-and-run-defaults).
- [x] Dogfood inspection acceptance: golden `wsr inspect` output for the real `.github/workflows/example-*.yml`
  with directory, `PATH`-command and source sentinels showing no execution (`crates/wsr/tests/dogfood.rs`).
  Static inspection only, not execution support.
- [x] Roadmap Gate 1a (static inspection, D-031): dogfood acceptance (B-6) and the GitHub 500 KB
  warning (B-7, [contract](../cli/README.md#static-workflow-inspection)). Gate 1b (Component
  compilation and planning) remains unmet.
- [x] Job `timeout-minutes` and run-step `shell` in inspection: literal positive number or
  unevaluated timeout text, literal nonempty shell, reported as not applied/not selected. Unknown
  shells and malformed `uses` references are invalid (B-14; shape only, nothing resolved).
  See [timeout and shell contract](../cli/README.md#job-timeouts-and-step-shells).
- [x] Workflow and job `permissions` in inspection: `read-all`/`write-all` or a pinned-schema
  scope→level mapping, reported as requested and not granted. See [permissions contract](../cli/README.md#requested-permissions).
  No token, effective-permission computation or enforcement.
- [x] Workflow `run-name` in inspection: strict optional string, literal versus unevaluated
  classification of the whole decoded text and escaped rendering. See [run-name contract](../cli/README.md#unevaluated-run-names).
  No expression parsing/validation, context lookup or default application.
- [x] Diagnostic text matches the category (B-20): a recognized-but-uninspected schema key reads
  ``unsupported field `x`; this field is not inspected yet``; unknown keys keep serde text; step
  `background`, `wait`, `wait-all` and `cancel` are `Invalid` (pinned reader default); invalid `on`
  keys and dispatch fields name event or field. Verified by `diagnostics.rs`, `triggers.rs`,
  `environment.rs` and one CLI stderr test; dogfood goldens unchanged. See
  [record](../implementation/inspection-diagnostic-text.md).
- [x] Job `environment` in inspection: name, `url` and `deployment` as literal or unevaluated text,
  never selected; no protection rules evaluated (B-19). See [contract](../cli/README.md#job-environments).
- [x] Job `outputs` in inspection: sorted names with literal or unevaluated text, never resolved
  (B-18). See [contract](../cli/README.md#job-outputs).
- [x] Job and step `continue-on-error` and step `timeout-minutes` in inspection: literal or
  unevaluated, never applied (B-17). See [contract](../cli/README.md#continue-on-error-and-step-timeouts).
- [x] Workflow and job `concurrency` in inspection: group, `cancel-in-progress` and `queue` as
  literal or unevaluated text, never applied (B-16). See [contract](../cli/README.md#workflow-and-job-concurrency).
- [x] `on` events in inspection: scalar, sequence and empty-body mapping forms of every pinned-schema
  event, in source order, never evaluated or subscribed to; event configuration is unsupported (B-15).
  See [trigger contract](../cli/README.md#trigger-events).
- [x] `push`, `pull_request` and `pull_request_target` branch, tag and path filters in inspection:
  pattern lists in source order, never matched (B-22). See [contract](../cli/README.md#event-filters).
- [x] Reusable-workflow call jobs in inspection: `uses`, `with` and `secrets` as written; the
  referenced workflow is never opened, loaded or resolved (B-23). See [contract](../cli/README.md#reusable-workflow-calls).
- [x] Job and step `name` and job `runs-on` expressions in inspection: kept as unevaluated text, never
  evaluated or used to select a runner (B-24). See [contract](../cli/README.md#literal-runner-labels).
- [x] Job `container` in inspection: string image or mapping as written, never pulled, started or
  logged in to; passwords never printed (B-29). See [contract](../cli/README.md#job-containers).
- [x] Job strategies are inspected as source text, never expanded or applied (B-30; delivered on merge of its PR). See [slice record](../implementation/inspection-job-strategy.md).
- [x] Literal matrices inspect at any size; only alias amplification is rejected (B-32; delivered on merge of its PR). See [slice record](../implementation/inspection-matrix-size.md).
- [x] Step `run` scripts are classified during decode without being retained; alias-amplified scripts are rejected unechoed under the same twice-source-plus-64-KiB bound (delivered on merge of its PR). See [contract](../cli/README.md#static-workflow-inspection).
- [x] Job `needs` streams without a generic YAML value; alias-amplified dependency lists are rejected unechoed under a separate twice-source-plus-64-KiB bound (delivered on merge of its PR). See [contract](../cli/README.md#static-dependency-inspection).
- [x] The content of workflow `on` is charged against its own twice-source-plus-64-KiB bound before it is parsed; alias-amplified filters and `workflow_dispatch` input text are rejected at `on` unechoed, and literal or small aliased content is unchanged (delivered on merge of its PR). See [contract](../cli/README.md#static-workflow-inspection).
- [x] The workflow `description` is inspected as written (B-33; delivered on merge of its PR). See [slice record](../implementation/inspection-workflow-description.md).
- [x] Job `cancel-timeout-minutes` is inspected as source data, never applied (B-34; delivered on merge of its PR). See [slice record](../implementation/inspection-cancel-timeout.md).
- [x] `runs-on` group/labels selector mappings are inspected as written, never resolved to a runner (B-35; delivered on merge of its PR). See [slice record](../implementation/inspection-runner-selector.md).
- [x] Pull request activity `types` are inspected in source order, never matched (B-36; delivered on merge of its PR). See [slice record](../implementation/inspection-activity-types.md).
- [x] Step `run` expressions in inspection: a script with `${{` text is flagged in its step heading,
  never printed, evaluated or executed (B-28). See [contract](../cli/README.md#static-workflow-inspection).
- [x] `on` required in inspection: a workflow without it is invalid, as in the pinned root schema (B-25).
- [x] Manual-trigger mappings and input declarations in inspection: typed metadata/defaults,
  deterministic reports, explicit unsupported/dynamic diagnostics and distinct declaration states.
  See [manual-input contract](../cli/README.md#manual-trigger-input-declarations). No input binding,
  default application or expression evaluation.
- [x] Literal scalar/list runner requirements in inspection: source form/order/spelling retained,
  quoted list output, strict shape/member validation and unevaluated-expression diagnostics.
  See [runner-label contract](../cli/README.md#literal-runner-labels). No runner resolution or execution.
- [x] Explicit step identities in static inspection: source preservation/rendering, strict identifier
  rules, per-job duplicate diagnostics, and no-ID/cross-job/case/boundary regressions. See
  [step ID contract](../cli/README.md#explicit-step-identities). This does not bind step outputs
  or evaluate expressions.

- [x] Static job-dependency inspection: scalar/list `needs`, deterministic edge summaries,
  unknown-reference/self-cycle/multi-job-cycle diagnostics, and valid DAG/repeated-edge/deep-chain
  tests. See [dependency contract](../cli/README.md#static-dependency-inspection). This does not
  implement scheduling or complete the inspection milestone.

- [x] November 6: real CLI static source inspection under D-031, with deterministic job/step
  summaries, file/YAML/shape diagnostics, unsupported-field and expression rejection, and malicious
  command/sentinel tests. See [CLI contract](../cli/README.md#static-workflow-inspection) and
  [worker checkpoint](../implementation/inspection-progress.md). This is the first bounded slice,
  not the complete inspection milestone or an execution compatibility claim.

- [x] Standard Cargo TDD guidance and manual-only shell/Python dogfood workflows.
  `cargo test -p wsr-gha --test workflow_examples --locked` validates example trigger
  contracts and the shell workflow's native pass/fail script. It does not test GHA-to-IR
  translation or WSR execution; those remain unchecked below.

- [x] Offline validation corpus foundation: catalog validation, pinned upstream snapshot integrity,
  native Python pass/failure references, and Cargo integration coverage. See
  [tests/README.md](../../tests/README.md). This does not validate WSR workflow execution or security.
- [x] Sixteen-product-crate Cargo workspace and binary entry point, with private template-based xtask tooling.
- [x] `verify-plan` checks the structure of experimental `wsr:plan/sh@0.1.0` and `@0.2.0` JSON on
  stdin through `ShellPlan`. CLI tests cover strict shapes, versions, `@0.2.0` timeout values, IDs,
  expressions, job order, the 1 MiB limit, no echo and no execution. No provider loading, grants or provenance; Gate 1b remains unmet.
- [x] `verify-plan --max-job-minutes N` requires every job of a valid plan to declare a timeout of at
  most N minutes. CLI tests cover the boundary, later jobs, `null` and `@0.1.0` refusal, usage, plan
  errors first and no echo. It checks declarations only; no timeout is enforced.
- [x] `verify-plan --layers` counts a valid plan's jobs per dependency layer, without IDs or scripts.
  CLI tests cover both schemas, later roots, out-of-layer-order jobs, repeated prerequisites, the
  timeout policy and refusals without stdout. It describes declared depth, not runtime concurrency.
- [x] `verify-provider --compiler-abi --max-bytes N --compiler-pin FILE` reads the digest from an
  explicit experimental JSON pin instead of `--sha256`. CLI tests cover strict fields, versions,
  file type and size limits, digest and shape mismatches, usage and no echo. Provider and version
  are unauthenticated declarations; no discovery, lock file or execution. Gate 1b remains unmet.
- [x] `verify-provider --compiler-abi --max-bytes N` applies the existing Component, import,
  interface, function and byte-signature checks to the experimental `wsr:provider/compiler@0.1.0`
  `compile` shape. CLI tests cover an import-free synthetic Component, parity with the manual
  flags, a different version, function name and type, an import, earlier-check precedence and
  usage conflicts. Not a stable contract; no protocol, identity or trust check, loading or
  execution. Gate 1b remains unmet.
- [x] `verify-provider ... --require-function NAME --byte-signature` requires that function to be
  synchronous from exactly one `list<u8>` (any label) to `list<u8>`, using validated types. CLI
  tests cover a synthetic Component with direct and aliased byte lists, wrong parameter, result
  and arity, a missing result, an async function, check precedence, usage and no echo. No payload
  schema, protocol or trust check, loading or execution; Gate 1b remains unmet.
- [x] `verify-provider --component --require-interface NAME --require-function NAME` requires an
  exactly named direct function export in the selected instance. CLI tests cover a synthetic
  Component that re-exports an imported function, empty and nested instances, wrong names and
  kinds, check precedence, usage errors and no echo. No signature check, loading or execution;
  Gate 1b remains unmet.
- [x] `verify-provider --component --require-interface NAME` requires an exactly named top-level
  Component instance export. CLI tests cover an exported empty instance, version, case and name
  mismatches, a missing export, a type export of the same name, `--no-imports` combination and
  precedence, and the required `--component`. No WIT signature, trust or protocol checks.
- [x] `verify-provider --component --no-imports` rejects a validated Component that declares any
  top-level import without echoing names. CLI tests cover an imported function rejected only with
  the flag, an import-free Component, digest and validation precedence, and the required
  `--component`. Nested imports are not inspected separately; no execution or safety claim.
- [x] `verify-provider --component --max-bytes N` validates the digest-matched bounded bytes as a
  WebAssembly Component binary (wasmparser). CLI tests cover an empty Component, core module
  rejection, a malformed body after a valid header, digest and bound precedence, and the required
  limit. No loading, execution, WIT or trust checks; Gate 1b remains unmet.
- [x] `verify-provider --max-bytes N` bounds hashing and rejects matching prefixes with trailing
  bytes. CLI tests cover exact fits, oversized input, malformed limits and digest failures.
- [x] Gate 1b building block: `wsr verify-provider --sha256 HEX` streams stdin and checks only its
  SHA-256 against a lowercase-hex pin. CLI tests cover FIPS and independent binary vectors,
  mismatch, empty input, malformed pins, read errors and help, without echoing pin or input.
  No provider loading, signatures, identity, protocol or pin storage; Gate 1b remains unmet.
- [x] D-035 static dependency preview for explicit files. Executable CLI tests cover ordering, repeated edges, invalid references and unsupported flags. No execution or Gate 1b claim.
- [x] `run --dry-run --job ID` limits that preview to the exact job and its transitive needs. CLI tests cover diamond and repeated needs, preserved order and flags, case-sensitive and escaped unknown IDs, whole-workflow validation and the `--dry-run` requirement. No execution.
- [x] Repeated `--job` selections share one dependency traversal. CLI tests cover duplicate targets, shared needs, layer ordering, unknown IDs and Linux checks across the selection.
- [x] Static `run --dry-run --layers` groups jobs by dependency depth. CLI tests cover
  parallel roots, unequal paths, repeated edges, annotations and `--job` filtering.
- [x] Dry-run `--layers --max-parallel N` packs the FIFO order into equal-duration rounds of at
  most N jobs. A CLI test covers mixed depths, spare slots filled across depths, serial and
  unbounded capacity, `--job` selection, unchanged longest chain and invalid or unpaired values.
  Not a scheduler, timing estimate or execution plan.
- [x] Dry-run `--steps` lists step kinds. CLI tests cover selection, ordering, omitted values,
  conditions, run expressions, unresolved calls and the dry-run requirement.
- [x] Dry-run `--steps` appends a run step's declared shell and origin (step, job defaults,
  workflow defaults). A CLI test covers override order, per-field defaults, built-in names, custom
  redaction, unevaluated job defaults without fallback and unchanged rows without a shell. Not
  shell selection or invocation.
- [x] Dry-run `--timeouts` lists declared job and step `timeout-minutes` and job
  `cancel-timeout-minutes` per previewed job. A CLI test covers `--job` needs and omitted jobs,
  numbered step rows, `--steps` combination, unevaluated redaction, no inferred defaults and
  unchanged output without the flag; another covers the dry-run requirement. Not enforcement.
- [x] Static `--longest-chain` traces one dependency path by job count. CLI tests cover unequal paths, ties, repeated needs and selected roots.
- [x] Dry-run ordering, layers and longest chain share one private validated dependency order over job IDs and needs (D-035 planning step). Unit tests cover FIFO ties, repeated edges, releasing parents, duplicate IDs, unknown needs and cycles; existing CLI output is unchanged. Not a scheduler or execution plan.
- [x] Opt-in `run --dry-run --check-linux` static runner-label preflight (D-020/D-035) for
  exact scalar `ubuntu-latest`, `ubuntu-24.04` and `ubuntu-22.04`. CLI tests cover selected
  job and needs, unselected jobs, whole-workflow validation, refusal of lists, selectors,
  expressions, calls, macOS, Windows and unknown labels, and the `--dry-run` requirement.
  Label-only: no CPU, image, VM or execution evidence.
- [x] Opt-in `--linux-arch x64|arm64` with `--check-linux` declares the target guest architecture
  (D-035); arm64 accepts exact `ubuntu-24.04-arm` and `ubuntu-22.04-arm`. CLI tests cover both
  mismatch directions, unknown and dynamic runners, unselected jobs, prerequisites, invalid
  values and no execution. No host detection, emulation, VM check or execution.
- [x] Opt-in `run --dry-run --check-action-pins` requires 40-hex SHA refs on direct remote
  step actions and reusable calls of previewed jobs. CLI tests cover selection, local and
  docker skips, short, non-hex, tag and multiple-`@` refs, unechoed diagnostics and the
  `--dry-run` requirement. No fetching, resolution or trust evidence.
- [x] Opt-in `run --dry-run --check-docker-pins` requires a single `@sha256:` plus 64 lowercase
  hex digits on direct `docker://` steps of previewed jobs. CLI tests cover selection and needs,
  tags, empty image, uppercase, short, long, multiple-`@` and non-sha256 digests, redacted
  dynamic refusal, unechoed diagnostics and the `--dry-run` requirement. No image name,
  existence, pull or trust evidence.
- [x] Opt-in `run --dry-run --check-shells` requires every step of previewed jobs to be a run
  step whose nearest declared shell is static `sh` or `bash`. CLI tests cover selection and
  needs, step/job/workflow precedence, absent, custom, unevaluated and other shells, `uses`
  steps, reusable calls, unechoed diagnostics and the `--dry-run` requirement. No platform
  default, shell availability or execution evidence.
- [x] Opt-in `run --dry-run --check-static-graph` refuses previewed jobs with a job or step
  condition, matrix, dynamic strategy or reusable call, reusing the preview's unevaluated
  markers. CLI tests cover selection and prerequisites, each marker, combined markers,
  unechoed diagnostics, the unchanged default preview and the `--dry-run` requirement.
  Graph shape only: no expression, script or execution-readiness evidence.
- [x] Opt-in `run --dry-run --source-sha256 HEX` compares the SHA-256 of the exact workflow
  bytes read with a lowercase hex pin before parsing. CLI tests cover a match with `--job`
  selection, line-ending and malformed-YAML mismatches, invalid pins, unechoed diagnostics and
  the `--dry-run` requirement. Byte identity only: no authorship, review or trust evidence.
- [x] Opt-in `run --dry-run --literal-plan` strictly decodes the inspected bytes into a private
  plan (unconfigured `push` and `workflow_dispatch` triggers in scalar, list or mapping form,
  `ubuntu-24.04` jobs of one or more literal `shell: sh` run steps, optional
  scalar or list `needs`, optional positive u32 integer job `timeout-minutes`, step `shell: sh` explicit or inherited from
  exact workflow/job `defaults: {run: {shell: sh}}`, optional literal `name`s, no other fields; CLI and unit tests cover
  inherited acceptance and refusal of missing, null, other, overridden or extended declarations,
  equal previews for every accepted trigger form, and refusal of inputs, filters, repeated and other events). CLI tests cover single and numbered multi-step
  success, per-job sizes in dependency order for multi-job files with `--job` closure, without
  execution or script echo, whole-file fixed-message refusals including an invalid later step or
  unselected job, and the `--dry-run` requirement; unit tests distinguish equal-length scripts,
  keep step order and key scripts by job ID. Previewed scripts move into an opaque
  provider-neutral `wsr-engine` plan (IDs, dependencies, owned `sh` scripts in FIFO order) that
  the CLI derives byte counts from; engine unit tests cover equal-length distinct scripts, order,
  dependencies and refusals (empty plan or job, blank or NUL script, duplicate ID, later or
  unknown prerequisite). Job timeouts are retained per job as optional durations, without
  defaults or enforcement; unit and CLI tests cover distinct and absent values and refusal of
  null, quoted, zero, fractional, overflowing (including unselected) and expression values and
  step timeouts. Optional literal workflow, job and step `name`s are validated and dropped; CLI and
  unit tests cover unchanged previews and plan comparison and refusal of null, blank, NUL, non-string
  and dynamic names, including a later step or unselected job, and of `run-name`. Optional workflow and job
  `permissions: {}` is validated and dropped; CLI and unit tests cover unchanged previews and refusal of null,
  list, scalar, scoped (including an unselected job) and step declarations. Nothing is granted or enforced. Planning only: no execution, isolation or public plan schema evidence.
- [x] Opt-in `run --dry-run --literal-plan --check-plan` compares experimental `wsr:plan/sh@0.1.0`
  or `@0.2.0` JSON on stdin, after `verify-plan` validation, with the previewed plan. CLI
  tests cover `--job` closure, equal-length script, edge and order changes, missing and extra jobs,
  exact, changed, missing and extra `@0.2.0` timeouts, `@0.1.0` refusal of declared timeouts, invalid
  input, usage, no echo and no execution. No provider is loaded and plan origin is not checked;
  Gate 1b remains unmet.
- [x] Opt-in `run --dry-run --literal-plan --check-linux --linux-arch arm64` decodes the same private
  plan with exact scalar `ubuntu-24.04-arm` on every job through a separate fixed-label entry sharing
  the decoder. CLI and unit tests cover acceptance with `--job`, unchanged default and x64 subsets,
  refusal of mixed unselected, other arm, list, unknown and dynamic runners with a fixed message, no
  script echo, no execution, and `--check-plan` refusal before stdin (schemas record no
  architecture). Declared label only: no arm64 CPU, VM or execution evidence.
- [x] Opt-in `--plan-sha256 HEX` with `--check-plan` compares the SHA-256 of the exact bounded stdin
  bytes before decoding, then still requires plan equality. CLI tests cover a matching pin, changed
  whitespace, invalid JSON, size-limit precedence, a matching digest of an unequal plan, the source
  pin combination, malformed pins and usage. Exact bytes only; origin is not checked.
- [x] Opt-in `run --dry-run --literal-plan --max-job-minutes N` reuses the `verify-plan` timeout
  check on the selected closure. CLI tests cover limit boundaries, longer and missing own and
  prerequisite timeouts, ignored unrelated jobs, failure before `--check-plan` reads stdin, usage
  and an unchanged default preview. Declarations only; no timeout is enforced.
- [x] Opt-in `run --dry-run --literal-plan --print-script JOB:STEP` writes one decoded script to stdout
  after all requested checks. CLI tests cover exact bytes with and without a final newline, a raw
  control byte, later steps and jobs, arm64, an equal `--check-plan`, and empty stdout for refused files,
  failed checks, absent jobs or steps, malformed selectors and flag conflicts. Nothing is executed.
- [x] `wsr list` prints sorted direct regular `.yml`/`.yaml` files in `.github/workflows`
  without reading or following symlinks. CLI tests cover filtering, missing/empty directories,
  symlinked directories, a non-directory, escaped names and (Linux-only) non-UTF-8 names. No validation.
- [x] `wsr status` counts the same `list` candidates and reports `wsr.toml` as a present regular file
  or missing, reading neither. CLI tests cover counts, unchanged files, symlinked or non-regular
  config and discovery errors before stdout. No validation, bootstrap or execution.
- [x] Typed CLI argument definitions, help/version, command dispatch, and consistent placeholder diagnostics/exit codes.
- [x] CLI parser/executable contract tests and smoke coverage of all fourteen operational leaf paths: the seven placeholder leaves, `run`, `inspect`, `list` and `status` in `crates/wsr/tests/cli.rs`, and `verify-plan`, `verify-guest-result` and `verify-provider` in their own test files.
- [x] Early serializable types, legacy provider trait, and errors.
- [x] Experimental `wsr-shell` decoder for one guest step result (D-035; see
  [execution backends](../sandbox/README.md#current-scaffold)). Unit tests cover zero, nonzero and
  binary results, bad magic/version, every truncation, trailing bytes after one probe, the 1 MiB
  bound with overflowing lengths and no payload read, and fixed read-failure errors. A Unix-only
  deadline API reads an owned `UnixStream`; socketpair tests cover a distant deadline, an expired
  one, stalls before and after a complete result (missing EOF) and a slow drip. No guest
  transport, guest launch, VM or isolation evidence.
- [x] Experimental `wsr-shell` encoder writes one guest step result frame to a writer. Unit tests
  cover independent known bytes through short and interrupted writes, binary and empty round trips
  into the decoder, the exact 1 MiB limit, oversized logs refused with zero writes, and fixed errors
  for write, zero-length write and flush failures. A Unix-only deadline variant writes an owned
  `UnixStream`; socketpair tests cover a 1 MiB round trip into the deadline reader under
  backpressure with a distant deadline and a held clone (EOF from write shutdown), expired and
  oversized refusals with no bytes sent, a non-reading receiver refused by the deadline, and a
  closed receiver. No guest calls it; no guest transport, launch, VM or isolation evidence.
- [x] `verify-guest-result` decodes one captured guest result frame from finite stdin with that
  decoder and prints only the exit code and stdout/stderr byte counts. CLI tests cover exit 137,
  binary logs, the exact limit, malformed, truncated, trailing and oversized frames without echo,
  and usage errors. `--expect-exit CODE` refuses a valid frame declaring another code after full
  validation; tests cover 0, 37, 255, mismatches, malformed precedence and invalid or repeated
  values. Stdin has no deadline; the frame is not authenticated and nothing runs.
- [x] Opt-in ARM64 macOS [guest smoke](../sandbox/README.md#current-scaffold) boots a fixed synthetic
  guest without Docker: an explicitly prepared, SHA-256-pinned Kata Containers 4.4.0 ARM64 kernel,
  rechecked each boot, with a root-owned initramfs that PID 1 remounts read-only and probes each boot
  (`/probe` creation must fail with `EROFS` before start, hang or child). Its PID 1 forks
  and execs one fixed static `child` fixture and encodes its real exit code and memfd-captured logs.
  `tools/guest-smoke/test.sh` (December 18, 2026) checks decoded exits 0, 1 and 37, the exact mixed
  frame with distinct binary stdout and stderr, an 8 KiB write cut to 4097 bytes by `RLIMIT_FSIZE`
  and refused without a frame, `/init` start even on a hang (a 20 s watchdog at that date), refusal of a corrupted
  kernel copy before boot, `prepare` refusing a kernel override before download and no helper or VM
  service left. With the remount disabled, both `ok` and `hang` failed before the start marker.
  Every child runs as uid and gid 65534
  with no supplementary groups and `no_new_privs`; a credentials fixture checks these in the guest,
  gets `EPERM` regaining uid or gid 0 and must send an exact exit-0 marker frame
  (red as root, green after the drop). The child also starts with only stdio: after `dup2` the forked child
  closes descriptors 3 and above with Linux `close_range`, failing closed with no fallback. A
  descriptors fixture plants a non-CLOEXEC stdout copy at descriptor 1000; the child must see
  `EBADF` for 3–1023 and empty stdin and send an exact frame with stdout and stderr markers
  (December 18, 2026: red before `close_range`, its frame refused for a non-zero exit; green
  after). A `shell` mode runs one committed script as `/bin/sh -e /script` through the same path, using
  BusyBox from a SHA-256-pinned Alpine 3.25.1 aarch64 minirootfs that `prepare` caches. Its exact
  frame shows a real shell on `Linux aarch64` as 65534 and `-e` stopping at exit 43 (December 18,
  2026: red while PID 1 still ran `child`, green after). A corrupted or missing userland is refused
  before boot. A `workflow` mode runs, through that same path, the second of three steps of one committed
  workflow, as extracted by `wsr run --dry-run --literal-plan --print-script`. Its exact frame and exit 29
  differ from every other fixture (December 18, 2026: red while the mode was unknown, green after);
  a workflow WSR refuses, a failing extraction with output and an empty script are refused before any
  build or boot. In workflow mode only that step runs, and `wsr run` itself executes nothing.
  The job modes run all steps of one of that workflow's three fixed jobs in one boot, stopping at the first
  nonzero exit, with one frame per started step. Exact streams show exits 0 then 29 with no third frame, and
  a job that runs to its end; an overflow in step two withheld step one's frame (until December 25, 2026; see below). Failed, empty or
  more than 8 extractions are refused before boot (December 19, 2026: red
  while the modes were unknown, green after). The host's refusal of a missing or truncated frame, an extra frame, a trailing byte and a changed byte is tested only against a stand-in VM that returns a chosen stream, not a real guest. Steps share no state; leftover processes are not stopped.
  A local fault injection with an invalid `PR_SET_NO_NEW_PRIVS` value confirmed child failure, an empty frame file, CLI refusal and clean
  shutdown. Other setup, exec and capture failures remain untested. Developer evidence only: no CI,
  arbitrary workload, job or workflow execution, grant enforcement or isolation evidence.
- [x] `wsr-sandbox::append_job_scripts` appends a cpio `newc` archive of 1 to 8 ordered scripts (at most 1 MiB)
  to an in-memory initramfs (D-036 next step). Unit tests cover exact hand-written bytes, repeatability, base
  lengths 0 to 7 (zero padding, 4-byte start), ordered read-back with multibyte text, and refusals of 0, 9 and
  over-1-MiB jobs with the base unchanged (December 19, 2026: red against a stub, green after). On December 20,
  2026, `wsr run` connected this to the verified base image after setup. An offline Rust test failed
  against a stub (0 steps instead of 2), then passed with the exact expected image for the selected
  job in source order. The CLI validation and offline preview regression passed. No VM or job ran.
- [x] `wsr-sandbox::guest_init` returns a committed, SHA-256-pinned static ARM64 PID 1 (D-036). Unit tests check
  the digest and an ELF64 little-endian AArch64 executable without `PT_INTERP`. The smoke boots it in every mode
  and refuses an altered or missing copy before building; `test.sh` rebuilds it identically in two directories
  with separate empty caches, on one ARM64 Mac only (December 19, 2026: red against a stub, a build of the
  unfixed source and a `run.sh` without the check, green after). The same change fixes PID 1 reporting a
  generic failure when `SIGXFSZ` killed the child at the log cap: `job-overflow` now loops a shell builtin
  (red before, green after), and a killed step within the cap still sends no frame. `wsr run` still does
  not execute jobs, and this is not isolation evidence.
- [x] `wsr-sandbox::base_image` builds the deterministic base initramfs in memory from caller-verified BusyBox
  and musl loader bytes plus `guest_init` (D-036). Unit tests check every entry's name, order, type, mode, owner,
  links and contents, hand-written directory and symlink headers, repeatability, 4-byte length and appending a
  job (December 19, 2026: red against a stub, green after). One manual boot per job on one ARM64 Mac, not a
  repeatable test, ran the pinned kernel on this image with scripts added by `append_job_scripts`:
  `passing` gave exits 0 and 0; `smoke` gave 0 and 29 with no third result. `wsr run`
  still does not execute jobs, and it is not isolation evidence.
- [x] `wsr-sandbox::read_pinned_file` loads a guest asset only if its SHA-256 equals a lowercase pin and it fits a
  byte limit (D-036). Unit tests cover exact bytes, an empty file, one changed byte, truncation, the limit
  (`u64::MAX` included), a missing path, a directory, a symlink, a FIFO read under a bounded wait, and bad pins
  (December 20, 2026: red against a stub; mutations dropping the limit check, the digest check and link
  refusal each failed one test). It downloads nothing, `wsr run` still does not execute jobs,
  and it is not isolation evidence. Only Unix opens with `O_NOFOLLOW`.
- [x] `wsr-sandbox::read_tar_members` returns named regular files from an uncompressed tar stream in memory (D-036).
  Unit tests cover exact bytes and order, padding, every truncated prefix, duplicates, refused headers and
  extensions, both limits and read errors. A manual run on December 20, 2026, fed by `zstd` and `gzip`, returned the
  pinned Kata kernel digest and `tar`'s Alpine busybox and loader bytes, and refused limits one byte lower. Only the
  opt-in `tests/vm_boot.rs` reads the real Alpine archive; no test reads the real Kata archive. It does not decompress or download, `wsr run` runs no jobs, and it is no isolation proof.
- [x] `wsr-sandbox::read_tar_gz_members` does the same for a gzip archive in memory, reading the stream to its end
  (D-036). Unit tests cover every truncated prefix, corrupt magic, data, checksum and length, and both limits, also
  for bytes after the end marker (December 20, 2026: red against a stub, green after). It
  downloads nothing, `wsr run` still does not execute jobs, and it is not isolation evidence.
- [x] `wsr-sandbox::base_image_from_archive` builds the base image in memory from a local copy of the pinned Alpine
  archive and returns it only if it matches `BASE_IMAGE_SHA256` (D-036). Unit tests use a small synthetic archive:
  the pinned synthetic image, a truncated stream, a bad checksum, both limits, a missing member and wrong archive and
  image digests (December 20, 2026: red against a stub, green after). A manual run on the real archive gave the pinned
  image, 1,660,740 bytes; only the opt-in `tests/vm_boot.rs` builds it from the real archive. `wsr run` still does not execute jobs, and it is not
  isolation evidence.
- [x] `wsr-sandbox::kernel_from_archive` returns the guest kernel in memory from a local copy of the pinned Kata 4.4.0
  zstd archive only if it matches `KERNEL_SHA256` (D-036). Unit tests use synthetic frames: every truncated prefix, a
  corrupt header, block type and checksum, too large a window, a block whose sequences expand past 128 KiB, data after the frame, both limits, a missing
  member and wrong archive and kernel digests (December 20, 2026: red against a stub, green after). A manual run on
  the real archive gave the pinned kernel, 18,883,072 bytes; no test covers it. `wsr run` still does
  not execute jobs, and it is not isolation evidence.
- [x] `wsr-sandbox::ubuntu_image_from_tar_gz`, D-038 delivery item (a), converts a gzip tar in
  memory into a `newc` image: a root-owned 0755 `.`, then every member with its name, numeric owner, mode (setuid,
  setgid and sticky bits included) and verbatim symlink target. Unit tests decode the image with a separate reader
  and cover unsafe, reserved and repeated names, `TRAILER!!!`, parents that are not earlier directories (such as
  symbolic links), empty link targets, devices, FIFOs, extensions, truncation, gzip corruption and limits
  (December 28, 2026: red against a stub and, for the review's cases, the first version; green after). Part 2
  accepts pax headers setting only `atime`, `ctime` or `mtime` (not empty, with zero padding), and hard links to
  earlier regular files, which take the target's inode, mode, owner and group, with the group's link count and the
  contents once, on the first name. Its tests were red against part 1 and, for 100 links to one 64 KiB file (a
  6,631,084-byte image) and a `+12` record length, against the prototype; green after (December 28, 2026). Refusing an
  empty pax header and nonzero pax padding was red first: both converted. A hard link to a hard link already
  converted, with one inode and link count 3. An opt-in release-build test on one Mac, not run by hosted CI, converted
  the pinned archive in 0.36 s and matched Python's `tarfile` listing for all 3,413 members, 2 hard links and 3,412
  inodes: 101,299,064 bytes, SHA-256 `09434e87…31531561`. That Linux keeps the contents when it links later names
  comes from reading v6.18 `init/initramfs.c`, not from a boot. No milestone is claimed.
- [x] `wsr-sandbox::ensure_ubuntu_image`, D-038 delivery item (b), downloads the pinned Ubuntu Base 24.04.5 archive
  with system curl, converts it with `ubuntu_image_from_archive` (which only converts a local archive file) and stores
  the image under its derived digest, caching it for later offline calls.
  Offline unit tests show that short, long, altered and much too long archives store nothing; that a synthetic
  archive converts only for its own digest, and another digest is `ImageMismatch`; that bytes whose digest is not the
  pin are refused as `DigestMismatch` before anything is stored, through `ensure_asset` (red: stored under their own
  digest and reported `Missing`; green after); and that a damaged or oversize cached file is refused and left
  unchanged, with a stand-in transfer that would create a marker file never started (December 28, 2026: red against
  a stub, green after). An opt-in test, which hosted CI skips, downloaded the real archive into an empty directory on
  one Mac in release mode (4.0 s) through a wrapper that logged each curl start: one start, whose arguments ended
  with the pinned URL, then 101,299,064 bytes with the pinned digest, and the directory held only that file. A
  second call with a marker-creating transfer returned the same bytes and created no marker, and the public
  call returned the same bytes; a one-byte change to the cached file was refused with no transfer. `wsr run` does
  not use the image, no PID 1 or boot changed, and nothing was booted. Ubuntu support is not claimed.
- [ ] `wsr-sandbox::guest_init_ubuntu`, the first part of D-038 delivery item (c), is `init.c` built with
  `-DWSR_UBUNTU` and pinned by `GUEST_INIT_UBUNTU_SHA256`. Job mode only: it keeps `/` writable, requires it 0:0
  with mode 0755, appends `runner` (UID and GID 1001, locked shadow entry) and creates `/home/runner`, failing
  closed with no frame. Steps run as 1001:1001 with no supplementary groups and `no_new_privs`, from
  `/home/runner`, with only HOME and PATH set. Only stdout and stderr are limited, through pipes PID 1 drains,
  without `RLIMIT_FSIZE`. The pin and static-ELF tests cover both binaries (pin red with a wrong value, green
  after); `test.sh` rebuilds both byte-identically in two directories (red for altered bytes, December 28,
  2026); the BusyBox binary is unchanged. An uncommitted macOS harness, including `init.c` with its Linux-only calls
  shimmed, accepted 65,536 bytes and got the exact 13-byte record for overflow on either stream, in the first step
  or after an intact finished one (red until the magic was written first). The (d) boot test must cover overflow
  after a successful step. `wsr-sandbox::append_ubuntu_job` stages it in memory: one `newc` archive after the
  base, padded to 4 bytes, holding `init` (root-owned, 0555, one link, the exact `guest_init_ubuntu` bytes) then
  `script.N` as `append_job_scripts` writes them, sharing its refusals, which leave the buffer untouched. A unit
  test decodes the staged image independently for an aligned and an unaligned base: the base unchanged as a prefix,
  then those entries in order, `init` matching `GUEST_INIT_UBUNTU_SHA256` (red against a stub that staged only the
  scripts, green after; padding before validation fails the refusal test, December 28, 2026). That unit
  test stages no real cached image. `wsr run` has called it since #243 (December 28). The opt-in boot tests and
  recorded CLI runs below provide guest evidence. Ubuntu support is not claimed.
- [ ] The VM helper takes the guest's memory as a final `MIB` argument and refuses anything but 256 or 1024
  before configuring a VM (WSR-27, D-038). `run_helper` passes 256; `run_ubuntu_helper`, which
  `wsr run` uses since December 28, passes 1024. Unit tests check both values through a stand-in and, through the signed helper, eleven MIB
  refusals with exit 1 and the exact message (December 28, 2026). The old helper failed that test at its usage
  assertion, before any memory case ran. An earlier numeric parser accepted `+256`, `0256`, `+1024` and `01024` in
  a review probe; the test failed at `+256`, the first, and passes now that only the literal strings are accepted.
  `vm_boot::an_initramfs_the_size_of_ubuntus_runs_with_1_gib_but_not_256_mib` (opt-in, one Apple silicon Mac)
  appends a 101,299,064-byte zero file, the pinned Ubuntu base image's size, to the Alpine job image: with 1 GiB,
  a one-step job returned its exact frame; with 256 MiB, the guest stopped by itself with no frame in 14 of 14
  runs. One instrumented run's console log showed `child failed` from init; the exact cause of the 256 MiB
  failure was not established. That is a synthetic payload; that test does not boot Ubuntu.
- [ ] D-038 delivery item (d), first boot of the pinned Ubuntu guest. Opt-in `vm_boot` tests, not run by hosted CI,
  stage the cached image from `ensure_ubuntu_image` with `append_ubuntu_job` and boot it through `run_ubuntu_helper`.
  On one Apple M4 Max (36 GiB, macOS 27.3.1, December 28, 2026) all passed on their first run and in each of 7 runs of
  the whole opt-in suite. `ubuntu_job_runs_as_runner_on_a_root_its_steps_share` decodes two frames, exit 0 each. Step
  one prints `/etc/os-release`, equal to the archive's 400-byte `/usr/lib/os-release`, and writes a 128 KiB marker to
  `/tmp`; step two reads its size and contents, `id -un`, `-u` and `-g` give `runner`, 1001 and 1001 as in the
  `/etc/passwd` entry, `/` is tmpfs, `0:0 755`, and `touch /probe` fails with `Permission denied`.
  `ubuntu_logs_take_65536_bytes_per_stream_and_refuse_one_more` accepts 65,536 bytes and gets the exact 13-byte
  overflow record for 65,537, on each stream. `ubuntu_overflow_after_a_step_keeps_that_steps_frame` gets the first
  frame then that record. After each run the cached image still matches its pin. Temporary mutations each failed: UID
  1000, marker size 131,071, other marker contents, 65,535 bytes expected, 65,536 in the overflow step, a wrong cache
  pin, and 256 MiB (`TimedOut` after 60 s). The helper is unchanged, so `vm_helper_config` and `vm_helper_source`
  still apply. One-off observations from an uncommitted test (debug build): `stat -f /` showed 113,673 4 KiB blocks
  (465,604,608 bytes) with 87,397 free (357,978,112 bytes) after boot; `/proc` and `/sys` were empty, so `free` failed
  and `df /` warned that it could not read the mount table. The staged job image was 101,318,436 bytes in memory (a
  134,217,728-byte buffer) and in `/tmp`; the test process peaked at 124-128 MB resident (`/usr/bin/time -l`,
  including the 18.9 MB kernel). Loading the cached image took 0.23 s and the helper call, boot to result, 0.23-0.24
  s, in 3 runs. The VM's own memory and concurrent jobs were not measured.
  `orphaned_helper_stops_its_guest_after_seconds` failed intermittently during this work: the helper could inherit the
  pipe of the test's `ps` listing, which then blocked until the helper exited. PR #240 fixed that in the test.
  `ubuntu_proc_works_for_runner_but_refuses_kernel_settings` (December 28, 2026, same Mac, opt-in, not run by hosted
  CI) runs one step as `runner` after the Ubuntu PID 1 began mounting procfs (D-038 `/proc` note). Before that change
  it failed with `grep: /proc/self/mounts: No such file or directory`. After it, `/proc/self/mounts` lists
  `proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0`; `free` prints its header and `Mem:` row and
  `df --output=target /` prints `/`, with nothing on stderr; `/proc/self/status` shows UID 1001, an all-zero `CapEff`
  and `NoNewPrivs: 1`; writing `kernel.hostname` fails with `Permission denied` and leaves its value unchanged; and
  root-owned 0200 `/proc/sys/vm/drop_caches` is not writable (`test -w`, never written). The pinned kernel has no
  `/proc/sysrq-trigger`. It passed alone and in 2 runs of the whole opt-in suite; dropping `MS_NODEV` or adding
  `MS_RDONLY` each made it fail. `/sys` stays empty. Same-UID processes, including leftovers of earlier steps, can
  still inspect and affect each other through `/proc`: this is not isolation evidence.
  D-036's two device-access safety rows (December 29, 2026, same Mac, opt-in, not run by hosted CI), below the CLI
  through `run_ubuntu`, each after a control step that prints `ok`:
  `ubuntu_step_has_descriptors_0_to_3_and_root_only_consoles` lists descriptors 0-3 only (3 is `ls`'s own;
  it does not show what 0-2 open), `root:root 600` for `/dev/hvc0`, `/dev/hvc1` and `/dev/console`, then exit 2 with
  `ls: cannot open directory '/proc/1/fd': Permission denied`. `ubuntu_step_cannot_write_a_frame_to_the_result_port`
  runs `printf 'WSR\001' > /dev/hvc1`: exactly two frames, step 2 exit 2, empty stdout and stderr
  `/script.2: 1: cannot create /dev/hvc1: Permission denied`. `run_ubuntu` now also requires the helper call to end
  within the deadline plus 10 s. Each passed in 3 runs and 1 run of the whole opt-in suite. Temporary mutations each
  failed: writing to `/tmp` (step 2 exit 0), expecting mode 660, an extra open descriptor 4 and a 100 ms bound. This is
  no isolation evidence; the CLI acceptance rows were still to do (the delivery step 7 entry below covers them).
  D-036's two exhaustion rows (December 29, 2026, same Mac, opt-in, not run by hosted CI), the same way:
  `ubuntu_memory_hog_is_killed_by_the_guest_kernel` sees step 2 exit 137 with stdout `start` and stderr `Killed`
  (dash reporting perl's SIGKILL), and the console log the helper writes holds `Out of memory: Killed process N (perl)
  ... UID:1001`, in 14 of 14 observed runs of 6.0-6.2 s. `ubuntu_fork_bomb_overflows_its_log` sees the control frame,
  then the overflow record, in 13 of 13 runs of 1.6-2.2 s; a diagnostic copy keeping only the bomb's stderr showed
  dash's `/script.2: 1: Cannot fork` lines. No VM service remained after any run. Temporary mutations failed: `perll`
  (127), a bounded perl loop and `true | true` (exit 0), and `exit 3` for `b`. Without the console check,
  `sh -c 'kill -9 $$'` passed with identical frames. `head -c 65537 /dev/zero >&2` passes the fork-bomb test: its
  evidence holds only for its fixed script. Fixed cases on one Mac, not exhaustion in general and not isolation.
  The later entry below covers what the Ubuntu guest then showed; no Ubuntu support or milestone 2 is claimed.
  For D-036 (WSR-29, December 29, 2026), `ubuntu_job_runs_programs_created_by_an_earlier_step` passed through
  `run_ubuntu` on one Apple silicon Mac. The first step saw exit 126 before `chmod`. The next ran the shebang
  script and copied ELF by path, with the ELF reporting UID 1001. Opt-in, outside hosted CI. Isolation remains
  unverified. It passed in 6 observed runs; omitting `chmod` for the script made it fail with 126.
- [ ] `wsr run FILE --job ID` boots the pinned Ubuntu guest (D-038, December 28, 2026): `ensure_ubuntu_guest` (kernel,
  then Ubuntu image), `append_ubuntu_job` and `run_ubuntu_helper` (1 GiB), with no flag or BusyBox fallback. The
  admitted commands are unchanged. On one Apple M4 Max, opt-in and not run by hosted CI, all 10 `vm_examples` and 5
  `vm_teardown` tests failed first on the BusyBox notice or Alpine name, then passed; `vm_boot` passed unchanged.
  `guest_environment_does_not_inherit_the_host_marker` now has two `export -p` steps, each printing exactly `HOME`
  and `PATH` as supplied by PID 1 and `PWD='/home/runner'` as exported by the shell, and no `SHLVL`, which BusyBox ash exported. That output is consistent with the
  Ubuntu configuration (PID 1 and a shell that does not export `SHLVL`); it does not rule out another PID 1 or shell
  with identical exports, and does not show the rest of the root is Ubuntu Base. Mutations
  failed: `run_helper` (256 MiB) timed out after 300 s, and `ensure_guest` gave no results and Alpine errors.
  Debug build, `example-vm-pass.yml`: 8.2 s for the first run including the download, 0.50-0.55 s for five warm
  runs (BusyBox 0.26-0.28 s); `hang` exited at 300.561 s and `timeout` at 60.368 s. The next entry
  records what milestone 2 still needs; neither milestone 1 nor 2 is claimed, nor Ubuntu support.
- [ ] `wsr run` accepts six read-only lines (D-036, December 28, 2026) and `example-vm-ubuntu.yml` uses all of them.
  One Apple M4 Max, opt-in, not run by hosted CI. `vm_examples::ubuntu_example_shows_the_pinned_guest` runs the file
  through the `wsr` binary: exit 0, empty stderr after the notice, and stdout holding `PRETTY_NAME="Ubuntu 24.04.5
  LTS"`, `VERSION_ID="24.04"`, `aarch64`, UID `1001`, `runner`, `ls (GNU coreutils) 9.4` and `glibc 2.39`. It was
  red because the commands were refused, then green; the whole `vm_examples` suite passed (11 tests). A prefix match
  and a swapped `id -un` each failed the unit tests; the swap also failed the VM test. In a temporary guest probe
  (removed), `cat` mapped `libc.so.6` and `ld-linux-aarch64.so.1` and `ldd /usr/bin/ls` listed `libc.so.6`; the
  pinned archive's `ls` and `getconf` are ELF "dynamically linked" with interpreter `/lib/ld-linux-aarch64.so.1`
  (`file`, on bytes from the digest-matching archive, nothing run on the host). On December 29, 2026,
  GitHub's run of the same file (image `ubuntu-24.04-arm` version 20261213.212.1) succeeded and its step output was
  byte-identical to WSR's: 24 lines, 758 bytes
  ([comparison](../../tests/reference-runs.md#github-and-wsr-run-comparison-ubuntu-example--december-29-2026)).
  That covers these six lines only, not the full runner image, kernel, packages, environment or timing. The offline test
  `shipped_vm_examples_pass_wsr_run_validation` runs the `wsr` binary on every shipped `example-vm-*.yml` file and
  fails if it refuses one before the host checks (macOS on Apple silicon, the signed helper, an absolute `HOME`); it
  stops there on every host and starts no VM. Two temporary edits to the Ubuntu file made it fail: `timeout-minutes: 6`
  and `uname -a` in place of `uname -m`. The remaining checks within milestone 2 are Bash defaults and APT; milestone 1
  still comes first (D-038). Neither milestone 2 nor Ubuntu support is claimed, and this is not isolation evidence.
- [x] `wsr run FILE --job ID` escapes step logs on an interactive terminal (D-036 "Terminal output", December 29,
  2026). Unit tests through `stage_job` and a stand-in helper cover stdout as a terminal with stderr redirected, the
  reverse, and both redirected byte-identical; a direct test covers ESC, CR, BEL, DEL, U+009B, U+202E, a combining
  U+0301, an invalid byte and a truncated sequence at the end, and keeps LF, tab, quotes, backslash, `café` and `漢字`.
  Both failed first on unescaped bytes, then passed; swapping the stream flags and escaping tab each failed a test.
  On one Mac, real VM runs under a pseudo-terminal (`script`): a temporary build that let `echo` print ESC, BEL and
  byte FF showed `\u{1b}[31mred\u{7} \xffend`, and the raw bytes when redirected; the Ubuntu example, unmodified, showed
  the same lines as when redirected. No command accepted then was known to print such characters; redirected output
  stays untrusted, and this is not isolation evidence.
- [x] `wsr run FILE --job ID` fails a job whose step output has a possible workflow command, and hints at exit 127
  (D-036 "Silent wrong answers" and "Missing tools", December 29, 2026). Unit tests through `stage_job` and a
  stand-in helper cover stdout and stderr, a leading BOM, U+3000 before `::`, CR-separated and unterminated lines,
  `##[` mid-line, near misses that pass (`a ::b`, `# [`, `:`, `x::y`, `## [`), a command before a failed step and
  before a signal, a command outranking a lost write, and the hint for 127 only (not 1, 126 or 128). They failed
  first on the missing error and hint, then passed. On one Mac, a temporary build without the command list ran three
  jobs in real VMs: `::warning::x` on stderr before a step exiting 3, `##[group]b` with every step exiting 0, and a
  missing command. Each printed its logs and exited 1 with the expected messages. The 11 `vm_examples` tests passed
  on the normal build. No command accepted then was known to print such a line, and this is not isolation evidence.
- [x] `wsr run FILE --job ID` refuses a selected job whose scripts name `GITHUB_`, `RUNNER_` or `$CI`, `${CI`, `${#CI`
  (D-036 "Silent wrong answers", delivery step 4, December 29, 2026), before cache access and while the command list
  is still enforced. Unit tests cover the scan directly (14 matches, 12
  near misses, a comment, first match in byte order) and `admitted_scripts` (step 2 named though step 1 is
  unsupported; an unselected job's variable ignored). A CLI test shows the message, no script text and no `Library`
  directory for each name. Before the change, three unit tests and the CLI test failed on the missing message or
  newline; the workflow-command-from-a-failing-second-step case already passed. The 11 `vm_examples` tests still
  passed on one Mac. The scan does not find `printenv CI` or a name built at run time. Not isolation evidence.
- [x] Guest admission tests no longer rely on the command list as their backstop (D-036 delivery step 5, December 29,
  2026). Backstop steps such as `ls private` and `git status` are now variable-scan refusals; the tests only the list
  satisfies are marked for deletion in step 6. The CLI tests run `wsr` under `sandbox-exec` with the network denied.
  With `admitted_script` forced true, 4 unit and 3 CLI tests failed before the change; now only the 4 unit and 1 CLI
  list-only tests fail. Forcing `guest_variable` to None as well fails 6 unit and 4 CLI tests; three of the four CLI
  failures were `download failed (exit status: 6)`, the fourth hit its relative `HOME`. Both mutations were reverted.
  Test-only; product behavior is unchanged.
- [x] `wsr run FILE --job ID` passes every literal `sh` script that passes the remaining checks to the Ubuntu guest
  unchanged; the command list no longer applies (D-036 delivery step 6, December 29, 2026). Opt-in `vm_examples` tests
  `general_scripts_run_in_the_guest` (a pipeline, expansions, a program an earlier step created, beside an unselected
  job naming `$GITHUB_SHA`) and `a_missing_command_fails_with_127_and_the_hint` failed on the list refusal, then passed
  on one Mac, as did all 13 `vm_examples` and 5 `vm_teardown` tests; not hosted CI. #256 then deleted the list code.
  Not isolation evidence, a completed Ubuntu milestone or GitHub equivalence.
- [x] #256 deleted the unused command list (`PROBES`, `admitted_script`, `bare_text`, `quoted_text`) and its last test,
  `guest_command_boundaries` (D-036 delivery step 6). `assembles_only_selected_scripts_in_step_order` now stages
  `echo z | sort`. With the list check temporarily restored, that test failed on the refused pipeline; with the list
  gone it passed (default CI, December 30, 2026). No product behavior changed. Not isolation evidence.
- [x] D-036 delivery step 7, the CLI acceptance sweep (December 30, 2026): the table's rows now each have an
  opt-in or default CLI test. New: six `vm_teardown` tests, one per failing row (a missing command, a workflow
  command, device access, a result port write, the memory hog, the fork bomb), each running the table's script
  through the `wsr` binary with `timeout-minutes: 1` and asserting exit 1, the exact stdout and stderr, no helper,
  staged directory or new VM service afterwards, and exit within 70 s. Row 4's exact `echo "a=b" >> "$GITHUB_OUTPUT"`
  is one more case in `guest_refusals_name_the_job_and_step_and_touch_no_cache`. The `vm_teardown` tests and the two
  `vm_examples` tests for rows 1-3 passed on one Apple silicon Mac; the nine non-timeout `vm_teardown` tests passed
  in 12.7 s together, the new ones in 0.5-0.8 s each except memory (5.8-6.0 s) and fork (1.9-2.1 s). Their output
  matched the table with no difference. Through the CLI the memory row's evidence is `start`, exit 137 and `Killed`;
  the kernel's perl line stays in `vm_boot`, and the fork bomb's evidence is the overflow. Each new test failed
  under a temporary product edit, reverted: dropping the workflow-command check, rewording the 127 hint,
  treating exits 2 and 137 as success (three tests), ignoring an overflow, and a scan that skips `GITHUB_OUTPUT`
  (the `cli` test). Test-only. The VM tests are opt-in and not hosted CI; row 4's refusal is in the default suite. Not isolation
  evidence and not a closed gate. (Step 8 was later delivered; see the December 30, 2026 reference-run entry.)
- [x] Two shipped examples carry D-036 rows 1-3 (December 30, 2026, delivery step 8, first part):
  `example-vm-scripts.yml` (`sort | head` and `${x}-$((1 + 2))`) and `example-vm-missing.yml` (`wsr-missing-command`, fails
  on purpose). The dogfood guard failed (`every_dogfood_example_has_a_golden_case` and its twin) until each had a golden
  case; `shipped_vm_examples_pass_wsr_run_validation` accepts both. On one Apple silicon Mac, the opt-in
  `vm_examples::scripts_example_runs_a_pipeline_and_expansions` and `missing_example_fails_with_127_and_the_hint`
  gave stdout `a` and `wsr-3`, and exit 1 with the 127 line and hint, and all 15 `vm_examples` tests passed; not hosted CI.
  The GitHub runs followed; see the next entry. Not isolation evidence.
- [x] GitHub reference runs of those two files (December 30, 2026, D-036 delivery step 8), by manual dispatch from
  `main` at `4bcfeea`, recorded in [reference runs](../../tests/reference-runs.md). `example-vm-scripts.yml`: GitHub
  succeeded with `a` then `wsr-3`; WSR exited 0 with stdout exactly `a\nwsr-3\n`. `example-vm-missing.yml`: GitHub
  failed at step 1 with code 127 and `wsr-missing-command: not found`; WSR exited 1 with the same `not found` diagnostic (the script paths differ), its hint and the
  step 1 / code 127 error. No mismatch beyond the expected differences (script path, WSR's own lines, merged log,
  step numbering). The default test `compared_scripts_match_the_recorded_github_reference_runs` compares the complete decoded scripts, from `wsr_gha::literal_plan_arm64`, of the two
  files. It was red under each of a blank line added before `wsr-missing-command`, a changed `head` count and an added
  `- {shell: sh, run: echo extra}` step (each reverted; blobs checked), and now pins the three scripts. Three short scripts on one Mac: not general GitHub
  compatibility, Bash defaults, a matching runner image, timing or isolation evidence; no milestone or gate is closed.
- [x] `wsr-sandbox::append_ubuntu_job` stages Bash steps (December 30, 2026; the D-036 Bash note, staging only). Each
  step carries a `StepShell` (`Sh`, `BashDefault`, `Bash`); a Bash step's `script.N` is a fixed `exec /bin/bash ...
  /bash.N` line and `bash.N` holds the exact script. Unit tests pin the entry names, order, modes and bytes for a job
  mixing all three, and the limits with Bash steps. Two opt-in `vm_boot` tests ran through the real guest on one Apple
  silicon Mac (all 21 `vm_boot` tests passed in 61 s). They were red with the shells ignored (`false | true` passed under
  `Bash`; the probe step failed under dash) and green after. Seen in the guest: Bash 5.2.21 with `$-` `ehB`, `pipefail`
  off for no `shell:` and on for `shell: bash`, `sh` with `BASH_VERSION` empty, `false` and `false | true` (declared)
  ending the step with code 1, a missing command giving 127 with `/bash.1: line 2: nosuchcmd: command not found`, a script
  with quotes, `$`, backslashes and no final newline run verbatim, and `env` in Bash printing only `SHLVL=1` and
  `_=/usr/bin/env` beyond what it prints in the `sh` step. Dropping `-o pipefail` made both VM tests
  and the exact-bytes unit test fail (reverted). Not
  hosted CI, not CLI support (`wsr run` still passes only `sh`), not a GitHub comparison; no milestone or gate is closed.
- [x] `wsr run FILE --job ID` merges literal workflow, job and step `env`, nearest first (January 1, 2027; same D-036 note).
  A unit test pins the merge, name case and job scope, and the refused values at each level. The opt-in VM example below now sets all
  three. Both were refused before. One Apple silicon Mac; not hosted CI. The example
  [matched GitHub](../../tests/reference-runs.md#github-and-wsr-run-comparison-literal-env--january-1-2027).
- [x] `wsr run FILE --job ID` accepts literal step `env` (January 1, 2027; the D-036 step variables note, CLI slice).
  Unit tests pin accepted and refused names and values, quoted and unquoted. An opt-in `vm_examples` test gives an `sh` and a declared Bash
  step their own values, one with quotes, `$`, backticks and a newline, and a step between them none of these. It was refused with
  the whole-file message before the change. One Apple silicon Mac; not hosted CI. A first
  [GitHub run](https://github.com/ectorial/wsr/actions/runs/53198846660) of `example-vm-env.yml` differed only in unquoted `-0`, which GitHub
  changed to `0`. WSR passed `-0` and now refuses it (unit test red, then green). The example now quotes it and also sets
  unquoted `false`, `-7` and `-999999999999999`, and that version [matched](../../tests/reference-runs.md#github-and-wsr-run-comparison-literal-env--january-1-2027).
- [x] `wsr-sandbox::append_ubuntu_job` sets variables per step (December 31, 2026; the D-036 step variables note,
  staging only). A unit test pins the exact lines, entries and byte limit. An opt-in `vm_boot` test gives an `sh` and both
  Bash steps a value with quotes, `$`, backticks, a backslash and a newline, an empty value and an unusable
  `PATH`, and a fourth step none. Each step saw its own values and the fourth saw the defaults. The VM test was red with variables ignored and with `'` left
  unescaped (both reverted). One Apple silicon Mac; not hosted CI, not CLI support (`wsr run` passes none and still
  refuses `env`), not a GitHub comparison; no milestone or gate is closed.
- [x] `wsr run FILE --job ID` runs Bash steps (December 30, 2026; the D-036 Bash note, CLI slice). A step's shell is its
  `shell`, else the job's, else the workflow's `defaults.run.shell`: `sh`, declared `bash` (`pipefail`) or none (Bash
  without `pipefail`); any other shell anywhere refuses the file. `--dry-run --literal-plan` and its
  `--check-plan` comparison still accept only `sh`, which unit tests pin for both runner labels. Red first: the unit tests failed while the decoder
  refused Bash, the assembled-image test failed with every step staged as `sh`, and both new `vm_examples` tests were
  refused with the whole-file message with the CLI entry point made sh-only again (reverted). Then green on one Apple
  silicon Mac: `cargo xtask ci` passed (509 tests), and all 17 opt-in `vm_examples` tests passed, including
  `example-vm-bash.yml` (stdout `two of 3`, `pipefail off`, `double brackets`, `pipefail on`) and a `false | true` step that
  fails with code 1 under `shell: bash` and passes with no shell. Not hosted CI. `example-vm-bash.yml`
  later matched GitHub's output ([record](../../tests/reference-runs.md)); no milestone or gate is closed.
- [x] `wsr run FILE --job ID` and `--literal-plan` refuse YAML tags and repeated anchor names (December 31, 2026; the D-036
  note). The decoder unit test was red on `shell: !!map bash`, which main accepted. It also covers verbatim and `%TAG`
  tags, a repeated anchor that gave step 4 the wrong script, tags and anchors in flow keys or after U+0085, U+2028 or
  U+2029, and tag-like script text that stays accepted. A CLI test pins the message. Local tests only, not a GitHub comparison; no milestone or gate is closed.
- [x] `wsr-sandbox::store_guest_asset` writes bytes into a given directory as `sha256-<hex>` through a synced temporary
  file and a rename (D-036). Unit tests cover exact names, repeated and concurrent stores, replacing a damaged file
  or a symlink, a directory at the final path, a directory that cannot be created, a write that fails partway and
  Unix modes (December 20, 2026: red against a stub, green after; mutations caught). Durability after power loss is
  untested. `wsr run` still does not execute jobs, and it is not isolation evidence.
- [x] `wsr-sandbox::load_prepared_guest` returns the stored kernel and base image only if both match their pins
  (D-036), and tells an absent file from a damaged or unreadable one. Unit tests use small files with test digests:
  exact bytes, and for each file an absent, damaged, dangling symlink and directory case (December 20, 2026: red
  against a stub, green after; mutations caught). A manual run on the real archives stored and loaded both files; no
  test covers it. Nothing calls it, `wsr run` still does not execute jobs, and it is not isolation evidence.
- [x] `wsr-sandbox::ensure_guest` downloads and verifies missing guest assets. Offline unit tests on
  December 20, 2026 failed on missing files before implementation and passed after, covering retry,
  verified reuse and refusal of damaged files. A manual cold download into a temporary directory returned
  the pinned 18,883,072-byte kernel and 1,660,740-byte image, then a warm call returned identical bytes.
  On Apple silicon macOS, `wsr run FILE --job ID` calls this after validation.
- Historical: the next seven entries, through the guest smoke one, record the D-036 command grammar as it was. #255
  (December 29, 2026) stopped applying it and removed most of its tests. #256 deleted the last list test and the
  remaining list code. Their evidence stands.
- [x] Before guest setup, the CLI checks every selected script against the D-036 command grammar.
  Offline previews still accept richer literal scripts.
- [x] December 24, 2026: the grammar also admits `echo` with one whole single- or double-quoted word
  (D-036 refinement). Unit and CLI tests cover admission and refusal before cache access. The
  opt-in real-VM test `quoted_echo_prints_its_word_unchanged` passed on one Apple silicon Mac with exact
  stdout and stderr. Not compared on GitHub.
- [x] December 27, 2026: the grammar also admits whole-line `#` comments (D-036 refinement). A unit test
  covers admission and refusal. The opt-in real-VM test `comment_lines_are_ignored_by_the_guest_shell` was
  refused before the change and passed after on one Apple silicon Mac, with exact stdout and stderr, including
  the line after a comment that ends in a backslash. Not compared on GitHub.
- [x] December 27, 2026: the grammar also admits the exact line `export -p` (D-036 refinement). A unit test covers
  admission and eight refusals (`export`, `export  -p`, `export -p >&2`, `export -p A`, `export A=1`, `export -n A`,
  `export -p; id`, `export -p #x`). The opt-in real-VM test `guest_environment_does_not_inherit_the_host_marker` was
  refused before the change and passed after on one Apple silicon Mac; adding the marker to its expected stdout made it
  fail. Output differs from GitHub, which sets many more variables. Not compared on GitHub; not isolation evidence.
- [x] December 27, 2026: the grammar also admits the exact line `while :; do :; done` for timeout tests (D-036).
  The unit test covers admission and refusals, including an invalid line after the loop. The one-minute CLI test
  was refused at step 2 before the change. Both opt-in `vm_teardown` tests passed on one Apple silicon Mac with
  cached assets. Both saw a helper and a new VM service. After exit, the helper and staged directory were gone and
  no new VM service remained. Stdout was empty (WSR-19). Times below are from CLI spawn.
  Hosted CI skips these tests. No GitHub comparison or isolation evidence.
- [x] December 28, 2026: the grammar also admits `sleep N` with N from 0 through 300 (D-036), and the base image
  gains `bin/sleep`, a link to `/bin/busybox`. Unit tests cover admission, 15 refusals and the image layout; both
  image digests were recomputed by a separate Python script that first reproduced the old ones. The opt-in real-VM
  test `sleep_waits_in_the_guest` was refused at admission before the change; with admission alone it failed with
  `sleep: not found` and exit 127; after the image change it passed on one Apple silicon Mac: exact stdout
  `before`/`after`, empty stderr, and the `sleep 2` run took at least 1.5 s longer than the faster `sleep 0` run
  (about 0.3 s against 2.3 s). Hosted CI skips it. Not compared on GitHub; not isolation evidence.
- [x] The guest smoke's `job-builtins`, `job-builtin-false` and `job-unresolved` modes run `true`, `false`,
  `exit N` and `echo TEXT` (with ` >&2`) on the pinned BusyBox `sh -e` with `PATH=/bin`, whose only entries
  are `busybox` and `sh`. Exact frames: exit 0 with `ready` and `failed` on separate streams, then `exit 29`
  stopping the job; `false` exits 1; the control `id` exits 127 as not found. A unit test checks that the first
  two jobs pass the D-036 grammar. December 20, 2026, one Apple M4 Max: red (unknown mode, missing jobs), then
  green. Proves only these lines in this guest, not `wsr run` execution, Ubuntu compatibility or isolation.
- [x] After assembly, `wsr run` stages the verified kernel and job initramfs via `wsr-sandbox::BootFiles`.
  Unix tests cover exact bytes, private modes, concurrent guards and cleanup on drop and partial failure.
- [x] On Apple silicon `wsr run FILE --job ID` boots the job via `run_helper` (`run_ubuntu_helper` since #243) and decodes it with `read_guest_job_results`.
  `/bin/sh` stand-in unit tests cover pass, failure, stream separation, both timeouts, both output bounds, helper failures, bad
  results and failing writes (December 22, 2026, one Apple M4 Max: red against the old refusal, then green). Dogfood: an `echo` job
  exited 0; an `exit 29` job showed only started steps' logs and exited 1. The 20 s override was fixed later (WSR-16, below). Not Ubuntu compatibility or isolation evidence.
- [x] An overflowing step keeps earlier steps' logs: PID 1 sends their frames, then a payload-free header; `wsr run` prints them and names
  the step (D-036). December 25, 2026, one Apple M4 Max: decoder, stand-in and real-VM tests red, then green. Not isolation evidence.
- [x] D-036 log limit, December 25, 2026 on one Apple M4 Max (base `fe89742`). Decoder and real VM tests
  went red then green. `vm_examples` checked 65,536 bytes each on stdout and stderr and only earlier logs
  at 65,537 bytes on either stream. `vm_boot` used a loop in the guest to fill both streams in all eight
  steps and checked all 1,048,680 bytes. Literal commands would exceed the 1 MiB script budget.
  Preserving earlier logs after a signal unrelated to overflow was fixed later (WSR-19, below).
- [x] A later step killed by a signal keeps earlier steps' logs (WSR-19): PID 1 sends their frames, then the 13-byte
  marker `WSR-SIGNAL-v1`; `wsr run` prints them, names the step and exits 1. The killed step's own output is not shown.
  December 27, 2026, one Apple M4 Max: decoder, stand-in and real-VM tests. The VM test runs a synthetic script below
  the CLI, because no accepted command is known to kill its shell. A signal in the first step, or a setup failure,
  still returns no results. Not isolation evidence.
- [x] `wsr run` names which job limit it refused (WSR-17): `job 'ID' has N steps; at most 8 steps are allowed` or
  `job 'ID' decoded scripts total N bytes; at most 1048576 bytes are allowed`, never echoing script text. A CLI test
  refuses 1,048,577 decoded bytes and, at exactly 1,048,576, reaches admission without touching the guest cache. Red against the
  old combined message, then green; changing the check to `<` fails the exact-limit case. Not isolation evidence.
- [x] `wsr run` names the job and step of a refused `${{` or NUL script (WSR-15, D-036): `job 'ID' step N contains a
  ${{ }} expression, which is not supported` (or `a NUL byte`), never echoing script text. The decoder returns a typed
  refusal that the previews discard; any other shape problem, even beside one, keeps the whole-file message. A CLI test
  covers NUL, a single-quoted expression that admission alone accepts, an unselected job and the mixed case, each with an
  admission-refused step so no fixture reaches the guest. Only the NUL case was observed red (the test stops at its
  first failure); all pass green. Not isolation evidence. The selected job's message ends `; expected true, false,
  exit N, export -p, sleep N, echo TEXT, cat /etc/os-release, uname -m, id -u, id -un, ls --version or getconf GNU_LIBC_VERSION`; another job's ends `, which is not supported in any job of the file`, since it may use other
  literal commands. The test pins each ending with the trailing newline. Observed red for each ending, then green.
  D-036 step 6 (December 29, 2026) dropped the selected job's ending.
- [x] The VM helper no longer stops every job after 20 s (WSR-16, D-036). `run_helper` passes it a watchdog of the deadline
  rounded up to whole seconds plus 5 s, a backstop if `wsr` dies, and refuses deadlines over 300 s; the helper refuses a
  missing, non-integer or out-of-range (1 to 305) value before configuring a VM. The guest smoke passes 20. December 25,
  2026, one Apple M4 Max: stand-in and signed-helper unit tests red, then green. Opt-in `vm_boot.rs`: a looping step under
  a 25 s deadline timed out between 25 and 27 s, and the helper run directly with 3 on a looping step exited 124 within
  6 s, each leaving no VM service; both were red against the fixed 20 s watchdog (exit 124 after about 21.7 s).
  These runs used `run_helper` directly. The CLI then admitted the exact loop used to exercise the job deadline
  in the `hang` and `timeout` rows below. Not isolation evidence.
- [x] On Apple silicon, `wsr-sandbox`'s build script compiles `crates/wsr-sandbox/helper/vm.swift`, ad hoc signs it
  with only the virtualization entitlement and embeds it; `wsr run` stages it as mode 0500 beside the boot files
  and refuses setup in a build without it. A macOS ARM64 unit test checks `codesign --verify --strict`, the
  entitlement and that the staged helper runs to its usage error (December 21, 2026, one Apple M4 Max: red
  against a `None` stub, then green). The package includes both helper sources. Cross builds, other
  hosts and Macs without `swiftc` embed no helper; how releases ship and sign it stays open (D-036).
- [x] `wsr run` refuses a build without the helper after admission and host checks, before HOME, cache access or
  download. A unit test injects no helper and a recording preparation step (December 21, 2026, one Apple M4 Max:
  red with preparation called, then green). A helper-less dogfood build left an empty HOME untouched; previews stay offline.
- [x] `wsr-sandbox::supervise_helper` starts the VM helper with stdin closed and polls it, sleeping at most the
  remaining time. A status first seen at or after the deadline returns none; a still running helper gets SIGKILL
  and is reaped. A failed kill returns its error and may leave the helper running; reaping after SIGKILL has no
  further bound. Unit tests use host `true`, `false` and `sleep` as stand-ins: exact codes, a kill within 5 s of a
  100 ms deadline, `ps` no longer listing either child, and an already reaped success with a zero deadline
  returning none (December 21, 2026, one Apple M4 Max: red against a single non-killing poll, then green; red
  again for the late status, then green; removing the reap is caught). A failed kill is untested.
  `BootFiles::run_helper` and `BootFiles::run_ubuntu_helper` both reach it through `run_with_memory`; the VM-stop check is under `run_helper` below, and step-versus-job process
  lifetime (WSR-04) is untested. It is not isolation evidence.
- [x] `wsr-sandbox::BootFiles::run_helper` runs the staged helper as `KERNEL INITRAMFS OUT "job N" SECONDS 256` with an empty
  environment under `supervise_helper`. Only exit 0 reads `result.bin`, up to the helper's 1 MiB plus eight headers; a
  missing or larger file is an error, another exit is a failure with its code, and an exit first seen at or after
  the deadline a timeout. Reaping after SIGKILL and reading the file have no time bound. Unit tests stage
  `/bin/sh` stand-ins, restaged up to 100 times on Linux `ETXTBSY` (that retry not triggered on macOS): exact
  arguments and empty `HOME`, exit 124, a missing result, the bound and one byte over, and a hang reported as a
  timeout under a 100 ms deadline (neither the kill nor its timing is asserted there).
  On macOS ARM64 the real signed helper refuses a missing kernel with exit 1 and an exact `vm: cannot read` message,
  now checked in Swift before any VM is configured (December 21, 2026, one Apple M4 Max: red against a stub
  returning a failure, then green; removing `env_clear` or the bound is caught; the Swift check was red with a VM
  start error, then green). No guest boots in these unit tests. A literal 1,048,680 and the `vm.swift` source
  pin the bound (red when either side drifts by one byte). The opt-in `tests/vm_boot.rs`, run only with
  `--ignored` after `run.sh prepare`, boots the pinned guest (December 22, 2026, one Apple M4 Max, three green
  runs): a two-step job stops with exact frames, including `Linux aarch64`, in under 1 s. A 6 s deadline on a
  looping step returns a timeout within 8 s. Exactly one new VM service PID (matched by executable name)
  appeared, was in the last listing that finished before the helper's return (begun 0.09 to 0.35 s earlier;
  under 1 s required) and was gone within 5 s of the helper call's return (a VM that stopped by itself in the
  final sampling interval would look the same). Its CPU time of at least 3 s, against about 0.3 s for an
  idle guest, is the only sign the guest was in the loop. Red: leaving the helper running kept that PID alive,
  skipping SIGKILL waited 20 s for the watchdog, a 100 ms deadline saw no VM, an idle guest failed the CPU check,
  and `vm.swift` edits stopping the VM at 4 s or 5 s while the helper lived on failed the listing check (the
  previous test passed the 5 s edit). A panic in place of the helper call failed after 21 s instead of hanging.
  Other hosts and kills during boot are untested. `wsr run` now calls it, and
  descendants of a killed helper are not killed (WSR-04). It is not isolation evidence.
- [x] `wsr-shell::read_guest_job_results` decodes back-to-back guest frames for one job (D-036 next step): `steps`
  frames or fewer ending at the first nonzero exit, then end of stream, each stream at most 65,536 bytes, no results
  on any error (since December 25, 2026, an overflow returns the earlier results). Unit tests cover exact literal frames, every truncated prefix, extra frames and bytes with one probe
  byte, both limits refused before payload, bad headers, reader failures and a frame inside a log (December 19,
  2026: red against a stub, green after; two mutations caught). No index, authenticity, deadline or helper exit
  check; `wsr run` calls it only after the helper exits 0, and it is not isolation evidence.
- [ ] D-036 acceptance table, checked row by row against source and tests (WSR-16, December 27, 2026). None of this
  is isolation or Ubuntu compatibility evidence. No run records the table's preconditions, a Mac without Docker
  installed and networking off, so a row says what ran, not that it passed under them. `met` covers only the row's
  result; `partial` means some of it has evidence at the required layer; `open` means only lower layers do. A stand-in is a host `/bin/sh` in place of the helper: no VM boots. Since December 28 `wsr run` boots the Ubuntu
  guest, and every `vm_examples` and `vm_teardown` test cited below passed on it that day; the times in rows, the
  December 23 and 27 GitHub pass/fail comparisons, `vm_boot` tests at the `run_helper` layer and the guest smoke are
  from the BusyBox guest. This table tracks the original launcher acceptance; the delivery step 7 entry covers the
  general-script table.

  | Row | State | Evidence | Missing |
  | --- | --- | --- | --- |
  | `pass` | met | `vm_examples::passing_example_runs_every_step` (exit 0, exact stdout and stderr); the December 23 GitHub comparison in `tests/reference-runs.md`. The job is called `steps`, not `pass`. The comparison was recorded at `9be4172`; the VM test passed again at `027466e`. | Nothing in the result. |
  | `fail` | met | `vm_examples::failing_example_stops_at_the_failing_step`: the committed `example-vm-fail.yml` (step 2 `exit 29`) through `wsr run`: exit 1, exact stdout of steps 1 and 2 only, exact stderr naming `step 2 exited with code 29`, step 3 never runs; the [December 27 GitHub comparison](../../tests/reference-runs.md#github-and-wsr-run-comparison-exit-29--december-27-2026) of the same file at `27e0e47`. The job is called `steps`, not `fail`. | Nothing in the result. |
  | `hang` | met | `vm_teardown::a_hanging_job_leaves_no_helper_or_vm` runs `wsr run FILE --job hang` with the default deadline. Exit 1 at 300.117 s, stderr exactly the notice and `error: wsr run: the job timed out after 300s`. No helper, staged directory or new VM service remained at 300.186 s. | Nothing in the result. |
  | `timeout` | met | `vm_teardown::a_one_minute_timeout_leaves_no_helper_or_vm` runs `wsr run FILE --job timeout` with `timeout-minutes: 1`. Exit 1 at 60.324 s, stderr exactly the notice and `error: wsr run: the job timed out after 60s`. No helper, staged directory or new VM service remained at 60.394 s. | Nothing in the result. |
  | `overflow` | met | `vm_examples::an_overflow_keeps_the_finished_steps_logs`: through `wsr run`, exit 1, stderr names the 65,536-byte limit, earlier logs kept, either stream. The guest smoke's `job-overflow` (`test.sh:128`) keeps the first frame; the `SIGXFSZ` case is described under `guest_init` above. Guest layer only. `vm_teardown::an_overflowing_job_leaves_no_helper_or_vm` (opt-in, one Apple silicon Mac, December 27, 2026, not run by hosted CI): the same overflow job through the real `wsr` binary gives exit 1 with the same stdout and stderr; the helper (a child of `wsr`, found by its staged path) and a new VM service were seen running; after `wsr` exits that helper's PID and every process whose command contains its staged directory's name are gone, the directory is gone, and every VM service that was absent before the run is gone within 5 s of the exit. It assumes no other VM starts or stops meanwhile. `vm_teardown::an_overflow_that_kills_the_shell_on_stdout_leaves_no_helper_or_vm` and its `stderr` twin (same conditions, also December 27, 2026) run a job under `timeout-minutes: 1` whose step 2 fills one stream with 65,537 bytes, then runs `echo more` to it and loops forever; exit 1, the same stdout and stderr, and the same helper and VM checks, in under 1 s, not at the 60 s timeout. Without the `echo more` line the same job ended with `the job timed out after 60s` after 60.571 s, so the test can fail. The CLI test shows only that the shell stopped at that `echo`. `vm_boot::a_write_past_the_log_cap_kills_the_shell_with_sigxfsz` (opt-in, same Mac, one layer down, through `run_helper`) shows that such a write at the same 65,537-byte cap kills the guest's shell with `SIGXFSZ`: a child `sh -e` fills stdout and echoes again, and the step ends only if the child's status is exactly 153 (128 + 25), else it loops. The result is the exact 13-byte overflow header, in 0.70 s. With `trap "" XFSZ` in the child (reverted) the run ended `TimedOut` after 15 s. `init.c` installs no handler. | Nothing in the result. |
  | `boundary` | met | `vm_boot::guest_step_exports_only_the_expected_environment`, at the `run_helper` layer: the host's `CARGO_MANIFEST_DIR` is set, and `export -p` in the guest lists only `PATH`, `PWD` and `SHLVL` (the last two come from ash). `vm_examples::guest_environment_does_not_inherit_the_host_marker` runs the real `wsr run` with a marker variable set on the child process only and two `export -p` steps: exit 0, the full notice, each step's stdout exactly the Ubuntu PID 1's `HOME` and `PATH` and `PWD='/home/runner'`, and otherwise empty stderr (December 28, 2026, Ubuntu guest; on December 27 its one step printed the BusyBox guest's three variables). It does not compare GitHub's environment, which has many more variables. Every `vm_examples` test that boots a VM compares the first stderr line with the full warning, experimental and Ubuntu Base wording. Stand-in tests compare stderr with the notice constant. `vm_helper_source::helper_configures_only_boot_loader_cpu_memory_and_two_serial_ports` (runs on every host) reads `helper/vm.swift` as text and fails on any other `VZ` type, any `config.` member besides `bootLoader`, `cpuCount`, `memorySize`, `serialPorts` and `validate`, or a `serialPorts` list other than `[console.port, result.port]`. It checks the helper's source, not a running VM. The helper itself refuses, before `validate`, a configuration with any device list other than its 2 serial ports; `vm_helper_config` compiles it without the virtualization entitlement, with network, directory sharing, storage, console, USB controller and custom Virtio devices added and asserts exit 1 and the exact refusal, and checks that the unchanged helper gets past it. No VM boots. It needs Apple silicon macOS with a working `swiftc`, and console, USB and custom Virtio are added only on macOS 13, 15 and 27 or later. Hosted CI has no macOS job, so CI does not run it. | Nothing in the result. Beyond the row, the other seven device kinds and the serial port count have no test of their own. |
  | Refusals | partial | `guest_setup_follows_validation_and_skips_previews`: unknown job, two `--job`, `--yes`, unsupported command, `needs`, `timeout-minutes: 6`, an 11-step job and `ubuntu-24.04` each give exit 1, empty stdout and a stderr substring. `guest_refusals_name_the_job_and_step_and_touch_no_cache` also asserts no cache directory, and refuses exactly 9 steps with the full `job 'a' has 9 steps; at most 8 steps are allowed` line; `guest_setup_follows_validation_and_skips_previews` has an exactly 8-step job that passes the count check. `missing_helper_refuses_before_guest_preparation`: exact message, preparation not called. `run_without_exactly_one_job_names_the_rule`: no `--job` or two, exact message, exit 1 and empty stdout. Two cases run only on Apple silicon macOS with an embedded helper, and hosted CI has no macOS job, so CI does not run them. A damaged cached kernel (`guest_setup_follows_validation_and_skips_previews`): exit 1, empty stdout, the exact stderr `error: wsr run: guest setup failed: could not prepare the Kata 4.4.0 kernel: the file does not match its pin`, the file unchanged and no other cache file; the experimental notice is written only when a VM is about to start, so the exact stderr shows none did. A failed kernel download on a cache miss (`failed_download_on_a_cache_miss_names_the_asset_and_starts_no_vm`): the binary under `sandbox-exec` with the network denied (curl exit 6) and an empty `HOME`: exit 1, empty stdout, stderr beginning `could not prepare the Kata 4.4.0 kernel: download failed (` and ending `) from <Kata URL>`, and no cache directory created. The curl status text between is not pinned. Without a helper the first case expects `no signed VM helper`. With a valid kernel (`vm_examples::missing_base_image_with_a_valid_kernel_starts_no_vm` and `damaged_base_image_with_a_valid_kernel_starts_no_vm`, opt-in, one Apple silicon Mac, December 27, 2026 for Alpine and December 28 for the Ubuntu image, not run by hosted CI): the real pinned kernel is copied from the developer's cache into a temporary `HOME` and the binary runs under `sandbox-exec` with the network denied, on a workflow whose step would print a marker. With no image: exit 1, empty stdout, one stderr line from `could not prepare the Ubuntu Base 24.04.5 image: download failed (` to `) from <Ubuntu URL>`, and only the kernel file in the cache. With a damaged image file: exit 1, empty stdout, the exact stderr `... could not prepare the Ubuntu Base 24.04.5 image: the file does not match its pin`, the file, named by the literal pinned digest, unchanged and only those two cache files. Neither run boots a VM. Downloaded archives, for the kernel, Alpine and Ubuntu (`store::tests::a_wrong_sized_or_altered_archive_is_refused_and_stores_nothing`, runs on Unix hosts only, December 27, 2026; hosted CI runs it on Ubuntu once this lands, no hosted result yet): the real `ensure_kernel`, `ensure_base_image` and `ensure_ubuntu_image_with`, with their real pins, size limits, digest check and store, get their archive from `/usr/bin/head` instead of curl. A reply one byte short, one byte long, of the pinned size but all zeros, or 16 MiB too long each fail with the exact `{error:#}` text `wsr run` prints after `wsr run: guest setup failed: ` (the first two: `unexpected archive size from <URL>`; the third: `the file does not match its pin`; the last, where the writer dies of `SIGPIPE` once `download` stops reading: `download failed (signal: 13 (SIGPIPE)) from <URL>`), and no cache directory is created. Without `download`'s size check the short reply ends with the digest message and the test fails; without the archive digest check the exact-size reply ends with `the archive could not be read`. `setup_job` returns the error before it builds the job or stages a VM. `failed_guest_preparation_returns_its_error_and_never_runs_the_helper` (Unix hosts, a `/bin/sh` stand-in helper, no VM boots) makes `prepare` fail inside `setup_job`: the same error text comes back and the helper never ran. The same helper with a successful `prepare` does run, so the absent marker means something. | No run of the `wsr` binary downloads a wrong-sized or altered archive, so exit 1, empty stdout and no VM are not shown for that case through `wsr run`. The URLs are fixed and have no override. `wsr run` is shown to start no VM only for a damaged cached file and a failed download (Apple silicon only). The shared error path is by code reading. The failing-`prepare` test shows the helper never ran but does not observe staged files, so that nothing is staged is by code reading. D-038's December 28 note records why this is enough for `wsr run` to use Ubuntu; it does not complete the row. |
  | `ubuntu-24.04` | met | The last step of `guest_setup_follows_validation_and_skips_previews`: the same job under `ubuntu-24.04` is refused with exit 1, empty stdout and a message naming `ubuntu-24.04-arm`; the test rewrites the same temporary file so every runner label is `ubuntu-24.04`. | Nothing in the result. |
  | Linux host | met | The non-macOS branch of the same test: exit 1, empty stdout and a message naming Apple silicon. It passed on GitHub's `ubuntu-26.04` image in the [CI run for `027466e`](https://github.com/ectorial/wsr/actions/runs/52126993887). | Nothing in the result. |
- [x] CI/release workflow definitions (their existence is not runtime feature coverage).
- [x] Documentation distinguishes current scaffold, preserved prototype, accepted design, and proposals.

Design reconciliation on November 1, 2026 added D-024 and [GHA provider docs](../provider/gha/README.md).
Bun is now the intended GHA JavaScript compatibility runtime; this adds no implementation evidence.

## Not implemented in the current checkout

- [ ] Extend the field inventory and diagnostics beyond closed Gate 1a (D-035).
- [ ] Functional planning and executable canonical workflow compilation.
- [ ] Repository setup, configuration loading/generation, and provider bootstrap/pinning.
- [ ] Signed Component Model provider execution and canonical expression lowering.
- [ ] Workflow scheduling, expressions, matrices, outputs, and action resolution/execution.
- [ ] Bun-backed GHA JavaScript execution, action lifecycle, and qualified API compatibility.
- [ ] GHA environment/output/action-state channels and mixed component/system workspace tests.
- [ ] Component host, capability enforcement, and runtime/resource limits.
- [ ] Isolated Linux system execution on macOS and Linux hosts.
- [ ] Default permission policy and owner-authorized broad-access profile.
- [ ] Source snapshots, shared content store, artifacts, and structured execution evidence.
- [ ] Job/step state management, cancellation, timeout cleanup, and failure semantics.
- [ ] Engine reuse inside GitHub Actions.
- [ ] Global ready-job queue, memory-budget admission (D-032), dispatch and cross-repository coordination.
- [ ] Background lifecycle, authenticated local control and crash reconciliation.
- [ ] Verified runner/tool catalog provisioning and complete dependency closure.
- [ ] Cached action retention, offline acquisition rules and revocation enforcement.
- [ ] Repository-scoped telemetry and authorized shared resource correlation.
- [ ] Local evidence bundles, optional signing and connector delivery.
- [ ] Git hook management.
- [ ] Independent CI service, GitHub App deployment, remote workers, and Checks writes.
- [ ] Security/compatibility conformance suites or measured performance claims.

Seven operational command paths still report “not implemented yet” and exit with code 1.
`inspect` supports the [documented static subset](../cli/README.md#static-workflow-inspection); it does not prove execution support.
See the [CLI verification record](../archive/cli-skeleton.md#verification-record--2026-10-08).
Help and argument parsing do not
establish command functionality. Green scaffold CI is not proof of workflow execution or containment.

## Preserved prototype — not current completion

The local July 29 stash contains inspection/planning, snapshots/evidence, a development command
backend, and GitHub adapter work. The audit counted 29 test bodies but did not run them. These
features stay unchecked above until recovered, reconciled, tested, and present in the working implementation.
The original stash identity and recovery rules are recorded in [ARCHITECTURE.md](architecture.md).

<!-- {% endraw %} -->
