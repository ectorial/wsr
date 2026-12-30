# wsr delivery roadmap

```mermaid
flowchart LR
    I[Inspect] --> S[Enforce boundaries]
    S --> L[Useful local CI]
    L --> C[Cache and concurrent runs]
    C --> R[Optional reporting]
```

This is a staged direction, not a release/version schedule. [PLAN.md](decisions.md) owns decisions;
[CHECKLIST.md](status.md) owns implementation status. Creating a crate or writing a design does
not complete a runtime milestone. All execution milestones below remain planned.

## 0. Reconcile evidence and decisions

Preserve and inspect the July 29 prototype in an isolated recovery checkout. Record what compiles,
which tests run, what can be retained, and which assumptions conflict with the accepted design.
Resolve the first compatibility subset, security backend, wildcard scope, platform architectures,
and component host contract before calling a slice implementation-ready.

**Gate:** one coherent specification and recovery report; original stash retained. Documentation
can be synchronized before every design choice is resolved, provided open choices stay explicit.

## 1. Explain a workflow without executing it

D-034 splits this stage into two gates.

### 1a. Static inspection (D-031)

Inspect explicit local GHA files through the temporary built-in compiler: deterministic source
summaries, source diagnostics, explicit unsupported/dynamic classification, and the GitHub 500 KB
warning (D-032), with no execution.

**Gate:** the dogfood `example-*.yml` workflows inspect with expected output and inspection executes
no repository-controlled commands. Met by backlog B-3..B-7 (see [status](status.md)); this is static
inspection only, not execution or Component support.

### 1b. Component compilation and planning

Connect provider discovery/pinning and the compilation boundary to deterministic inspection,
source diagnostics, a minimal canonical model, and plan validation. Classify unknown or unsupported
behavior instead of silently discarding it. Define evaluation phases for dynamic expressions.

**Gate:** representative fixtures produce expected diagnostics and plans; invalid plans are rejected;
inspection executes no repository-controlled commands. This compilation/planning gate remains unmet.

## 2. Prove component security

Choose a runtime/WASI baseline and a minimal versioned WIT contract. Execute one useful component
with explicit grants, input identity, bounded resources, and structured results.

**Gate:** permitted behavior works and adversarial attempts at ungranted access fail. Runtime and
host assumptions are documented; signatures are not treated as proof of safe behavior.

## 3. Prove isolated Linux system execution

Select a backend for Linux jobs from macOS and Linux machines. Specify workspace/tool/service state,
filesystem/network/process restrictions, secrets, resource limits, and cleanup. Implement default
policy and the explicitly authorized broad-access exception within its eventual approved scope.

**Gate:** adversarial probes and timeout/cancellation cleanup pass; unavailable enforcement blocks
execution; workflow edits cannot grant permissions to themselves. Native macOS/Windows jobs are rejected.
A backend offering only container isolation must be refused on developer machines (D-035); test this
before the gate passes. No backend selection exists in the code yet.

## 4. Deliver useful local CI

WSR must reproduce supported Linux jobs locally on both macOS and Linux without Docker.
Verify the same pinned success and failure cases on hosts without Docker Engine, Docker Desktop
or assets supplied by either. Check exit status and expected logs on both hosts. The current
[guest smoke](../sandbox/README.md#current-scaffold) boots one fixed synthetic guest without Docker,
on ARM64 macOS only; it can run one fixed step or one fixed job of one committed workflow. `wsr run FILE --job ID` runs
one supported job in the pinned Ubuntu guest on Apple silicon macOS without Docker. Linux hosts remain unproven, and the
same pinned cases have not been verified on both hosts.
[D-036](decisions.md#d-036--execute-jobs-through-wsr-run-next) defines the first `wsr run` execution and its acceptance.

Combine compilation, validation, verified tool provisioning, qualified execution paths, job supervision, and results for a small tested
workflow. Expand dependencies, expressions, outputs, matrices, and actions only through named fixtures.
Keep immutable content separate from secrets, mutable run state, and unredacted logs.
Qualify Bun for a named GHA JavaScript subset, including lifecycle and state channels; prove workspace
visibility across component and Bun/system steps. Follow the [GHA gates](../provider/gha/validation.md).

**Gate:** users can inspect, run, and diagnose the supported subset; failure/skip/cancellation semantics
are tested; effective grants and environment identity are visible. No full compatibility claim.

### Ubuntu runner milestones

Follow [D-038](decisions.md#d-038--versioned-ubuntu-runner-images) in this order. Each milestone
requires evidence from real jobs. Record the tested host, image revision, architecture and limits
in [implementation status](status.md). Gate 3 still governs isolation claims.

1. **Finish the VM launcher.** Pass D-036 through the real CLI on Apple silicon. Check logs,
   exit codes, stop-on-failure, timeouts and cleanup in the Ubuntu guest, which `wsr run` always
   uses. Retain the BusyBox smoke and the BusyBox cases in `vm_boot` as cheap guest and helper regressions only.
2. **Boot Ubuntu ARM64.** Run an `ubuntu-24.04-arm` fixture in a pinned Ubuntu guest. Check
   `/etc/os-release`, CPU architecture, runner identity, Bash defaults, GNU utilities, APT
   and a dynamically linked glibc program. Compare with the same job on GitHub.
3. **Isolate writes per job.** Show that a file and a permitted offline package install survive
   across steps in one job and disappear in the next. Check base digests and cleanup after
   success, failure, cancellation and timeout, including concurrent jobs sharing one base.
4. **Resolve and cache images.** Exercise versioned labels and a simulated `ubuntu-latest`
   rollover. Reproduce the original resolution offline, reject corrupt content and test
   interrupted first-use downloads. Measure cold and warm startup, disk use and memory.
5. **Qualify toolchains and actions.** Compare PATH, versions and outputs with the recorded
   GitHub inventory. Start with checkout and Java/Maven, then cover Python and Node.js.
   Verify that setup actions activate the requested versions at the correct step and that
   unsupported requirements fail before execution.
6. **Qualify x64.** Establish native x64 Linux results, then compare the same x64 binaries,
   logs and exit codes under emulation on Apple silicon. Measure overhead. Test refusal when
   unavailable and explicit disclosure of any user-selected native ARM64 substitution.

Claim support only for the label, architecture, host and workload combinations that pass.
A moving alias needs fresh qualification when its target changes.

## 5. Prepared execution and multi-repository coordination

Prove verified cache hits without upstream calls, exact-pin acquisition on misses, retained pin
roots, revoked/corrupt-object rejection, tool dependency closure and setup-action timing.
Then define foreground/background ownership and implement device-wide admission across repositories.
D-032 admits jobs against the user's memory budget (default 5 GB, matching `ubuntu-slim`). Queue reasons and repository
metrics must explain waits without cross-repository data leaks.

**Gate:** networking-disabled execution works with prepared inputs, missing objects fail precisely,
normal YAML changes acquire approved inputs without warnings, and two repositories obey global
limits with cleanup/recovery evidence. No previous successful test result substitutes for execution.

## 6. Optional evidence publication and hosted reuse

Define local evidence identities, signing trust and a configured connector outbox. Qualify any
reuse of WSR inside GitHub Actions with its own wrapper/outer-boundary contract.

**Gate:** reporting outages preserve completed local results, duplicate retries do not re-execute
jobs, and receiver verification is explicit. Attestations alone do not satisfy required checks.

## Optional runner comparisons

[Arbitre](https://github.com/jdx/arbitre) and [act](https://github.com/nektos/act) are optional
references for compatibility, isolation and performance. GitHub Actions defines the workflow
semantics WSR targets. No milestone requires installing either runner, matching its features
or speed, or running a comparison. Agreement alone cannot establish WSR support.

Compare runners only on the same pinned fixtures, for example a simple Linux shell job and the
[Java Maven case](../implementation/java-e2e.md). Record the following for each run.

- the runner name and exact version, and the WSR revision
- the host OS and architecture, and the guest OS and architecture where they differ
- the execution mode, such as native host, container or virtual machine
- cold and warm wall-clock timings, with what each cache state contained
- which steps and jobs were skipped or rejected, kept separate from steps that actually ran
- step and job exit status, and redacted log evidence

A skipped, rejected or unsupported step is never counted as a pass. Never require an unsafe host
run to obtain a comparison. When a peer runner would execute repository commands directly on the
host, use a disposable isolated machine or record the comparison as not run. Report only observed
results, and keep timings tied to their recorded environment. Performance claims still follow
working WSR execution, as stated below.

## Later possibilities

Remote CI hosting with a GitHub App, durable workers and remote scheduling is later scope.
Remote/team cache, more providers, native macOS/Windows jobs,
and deployment workflows require separate evidence and decisions. No repositories or version
numbers are reserved for them by this roadmap.

Performance comparisons follow working execution and a reproducible workload/environment definition.
A content digest identifies an input; it does not make external dependencies deterministic.
