# wsr redesign plan

<!-- {% raw %} -->

```mermaid
flowchart LR
    D[Accepted decisions] --> S[Subsystem contracts]
    S --> T[Behavioral evidence]
    Q[Open questions] --> D
```

> Status: **pre-alpha design in progress; Java E2E resumed as an integration milestone**
>
> This document is the durable record of the design feedback loop. Confirmed decisions,
> rejected alternatives, unresolved questions, and their consequences are recorded here as the
> conversation progresses. The [Java worker contract](../implementation/java-e2e.md) records the
> bounded slice resumed on December 12, 2026. Unresolved architecture
> choices still require decisions.

## Documentation status and ownership

This is the authoritative product decision record. Accepted decisions describe planned behavior,
not implemented features. The current checkout is a CLI/workspace scaffold: `inspect` is
implemented as static workflow inspection (D-031) and `run --dry-run` previews static dependencies (D-035). Substantial prototype work remains in a local stash, separately from current
source and completion accounting.

Use [ARCHITECTURE.md](architecture.md) for source inventory and target boundaries,
[CHECKLIST.md](status.md) for implementation status, [ROADMAP.md](roadmap.md) for delivery gates,
and [the security model](../security/README.md) for the accepted trust contract and open exceptions.
Organization docs summarize these records. Historical drafts do not override them.

The December 12, 2026 owner authorization supersedes the [November hold](../implementation/java-progress.md).
The implementation loop may resume Java E2E under D-035. Prototype recovery remains separate.
The [crate inventory](../../crates/README.md#maintenance-dispositions--november-6-2026) records maintenance
dispositions and publication constraints without selecting new product interfaces or deleting packages.

## 1. Purpose

Design a from-scratch architecture and implementation plan for `wsr`. The design must not inherit
the current crate structure, runtime choices, compatibility claims, or roadmap without explicit
justification.

## 2. Confirmed product direction

### D-001 — Local-first, cloud-portable workflow execution

**Decision:** `wsr` will first provide an efficient and reliable way to execute GitHub Actions
workflows locally. The same system should later be deployable on infrastructure in any cloud.

**Product benchmark:** improve materially on `act`, especially where its container-based execution
is inefficient or unreliable. Reproducing GitHub's hosted control plane is not the initial goal.

**Architectural consequence:** workflow interpretation and execution must not depend on GitHub's
hosted service or on a particular cloud. Local execution is a real deployment target, not a test
double for a future cloud runtime.

**Still unresolved:** the meaning of “same system” across local and cloud, including which
components, protocols, artifacts, and semantics must remain identical.

### D-002 — Classified compatibility instead of a universal compatibility claim

**Decision:** Existing provider workflows are accepted through provider adapters. Compatibility is
reported per feature as native, faithfully emulated, fallback-required, unsupported, or unknown.
Unsupported and approximate behavior must be diagnosed rather than silently accepted.

**Architectural consequence:** compatibility analysis is a first-class compiler output. It is not
an incidental runtime error path.

### D-003 — Provider-agnostic core with a canonical workflow IR

**Decision:** GitHub Actions, GitLab CI/CD, Bitbucket Pipelines, and future systems enter `wsr`
through provider adapters. The execution core consumes a `wsr`-owned provider-neutral workflow
representation rather than provider YAML or provider-specific objects.

**Architectural consequence:** provider parsing, source semantics, expression languages, implicit
defaults, and diagnostic source locations belong outside the execution core. The canonical model
and its versioning are owned by `wsr`.

**Clarification resolved by D-004:** one source workflow produces one canonical workflow;
individual constructs may lower into zero, one, or multiple nodes. The former “1:1 mapping”
terminology question is not an outstanding decision.

### D-004 — Workflow-level mapping with construct-level lowering

**Decision:** One provider source workflow compiles into one canonical `wsr` workflow with complete
source traceability. Individual provider constructs may lower into zero, one, or multiple canonical
IR nodes.

**Rejected alternative:** requiring one canonical construct for every provider construct. That
would turn the provider-neutral model into an accumulating union of provider keywords and quirks.

**Architectural consequence:** adapters preserve provider source locations and provenance across
lowering. Semantics that cannot be represented canonically produce compatibility diagnostics or an
explicit fallback requirement; adapters may not pass opaque provider operations into the execution
core.

### D-005 — Common semantic kernel with controlled extensions

**Decision:** The canonical workflow IR models concepts shared across CI providers. Workflows,
jobs, steps, dependencies, conditions, variables, outputs, and similar concepts belong in the core
when provider research confirms a common semantic meaning.

Provider syntax is not copied directly into the core. An adapter lowers provider syntax into the
common model. Provider-exclusive behavior remains in the adapter when it can be expressed through
core concepts; behavior that cannot be expressed may require a controlled extension mechanism.

**Architectural consequence:** the IR is a semantic compatibility model, not the union of every
provider's YAML schema. Admission criteria for core concepts and runtime-visible extensions must be
defined before implementing adapters.

### D-006 — No cross-provider source translation

**Decision:** `wsr` will not export a workflow from one provider's syntax into another provider's
syntax. GitHub Actions to GitLab CI/CD and reverse translation are explicitly outside the plan.

**Preserved requirement:** every provider frontend must compile into the same canonical workflow
abstraction so the execution core remains provider-agnostic.

**Architectural consequence:** provider integrations are one-way compiler frontends. The canonical
IR needs semantic fidelity for validation and execution, but it does not need enough presentation
information to reconstruct target-provider YAML.

### D-007 — Rust trait as the provider frontend abstraction

**Decision:** provider integrations will implement a `wsr`-owned Rust trait that translates
provider input into the canonical workflow model and compatibility diagnostics.

**Architectural consequence:** the trait must depend on provider-neutral request, result, IR,
diagnostic, and capability types. It must not expose GitHub-, GitLab-, or Bitbucket-specific types
to the execution core.

**Clarification:** the Rust trait is the in-process host abstraction. A downloaded plugin cannot
directly become a Rust trait object because Rust crates are linked at build time and Rust trait
object layout is not a stable plugin ABI. A host-side trait implementation must delegate across a
separate stable plugin protocol.

### D-008 — Provider discovery and first-use plugin installation

**Decision:** the stock `wsr` binary reads repository configuration from root `wsr.toml` and
discovers provider workflow files. `wsr init` creates this configuration with GitHub Actions as
the primary provider (D-023). During repository setup, it resolves and installs the corresponding
official precompiled provider plugin
when it is not already available. For example, discovering `.github/workflows` selects the official
GitHub Actions provider.

Provider installation also occurs when `wsr` is reinstalled or reinitialized for a repository as
needed. Normal execution uses the installed, verified provider artifact rather than rebuilding a
Rust crate.

**Required lifecycle:** discover, resolve, fetch, verify, install/cache, connect through the host
provider abstraction, then compile the repository's workflows.

**Architectural consequence:** provider identity, protocol compatibility, artifact platform or
runtime compatibility, version selection, integrity verification, trust policy, cache location,
repository pinning, upgrades, offline behavior, and recovery from failed installation are product
requirements—not incidental download details.

**Boundary resolved by D-009:** providers use signed WebAssembly Components with a versioned WIT
contract. Native executable/IPC and dynamic-library/C-ABI formats were earlier candidates,
not outstanding alternatives for the accepted provider plugin boundary.

### D-009 — WebAssembly Component provider plugins with a WIT boundary

**Decision:** downloadable providers are signed WebAssembly Components implementing a versioned
WIT provider contract. Provider authors may implement a component in Rust or another supported
language; the installed artifact is a component, not a dynamically linked Rust crate.

The host contains a `ComponentProvider` implementation of the internal Rust provider trait. It
delegates provider operations across WIT to the selected component.

**Architectural consequence:** the WIT contract, canonical data encoding, protocol negotiation,
component resource limits, and host capability grants form a security and compatibility boundary.
Provider components receive no ambient filesystem, network, environment, credential, or secret
access. Required inputs are passed explicitly by the host.

### D-010 — Repository bootstrap and reproducible provider activation

**Decision:** repository-aware commands bootstrap providers when necessary:

1. find the repository root, read `wsr.toml` when present, and read existing provider pins;
2. discover provider fingerprints using logic built into the host;
3. resolve the official plugin compatible with the host protocol;
4. download to staging, verify identity, digest, and signature, then install atomically;
5. store the artifact in a shared machine cache and pin its exact identity for the repository;
6. instantiate it through `ComponentProvider`, compile workflows, validate the result, and continue
   with the requested command.

`--help` and `--version` never scan or download. `init` performs bootstrap explicitly; repository
commands such as `run` and `inspect` may bootstrap an uninitialized repository. Provider upgrades
are explicit. A cache hit for the pinned artifact requires no network access.

Official providers may be installed automatically with visible progress after discovery.
Third-party providers require explicit approval. Missing artifacts in offline mode fail with a
specific remediation rather than selecting an unpinned version.

### D-011 — Multiple providers are supported without implicit selection

**Decision:** one repository may configure multiple providers in `wsr.toml` and install and pin
those providers. The pin/lock schema and location remain open (D-023).
An explicit provider selection or unambiguous workflow path selects the provider for an invocation;
otherwise the configured primary provider supplies the repository default (D-023). If these inputs
conflict or selection remains ambiguous, `wsr` reports the problem rather than guessing. A primary
provider is a repository choice, not a restriction on installing or selecting other providers.

### D-012 — Provider plugins terminate at the compilation boundary

**Decision:** provider plugins parse provider expressions, apply provider defaults, classify
evaluation phases, and lower expressions into a canonical expression IR. They are not called during
workflow planning or execution after compilation succeeds.

The provider-neutral core owns deterministic evaluation at the appropriate phase, including event
and input binding, matrix expansion, job conditions, step conditions, status functions, and values
derived from completed step or job outputs.

**Architectural consequence:** a compiled workflow and its execution bundle contain no opaque
provider expressions or runtime callbacks into a provider component. Unrepresentable expressions
produce a declared extension requirement or compatibility diagnostic.

### D-013 — Shared content-addressed cache is a core subsystem

**Decision:** `wsr` maintains a central per-user cache shared across repositories. Repositories pin
logical identities and exact versions or digests; immutable content is stored once and reused by
every repository with matching requirements.

Candidate cache object classes include:

- verified provider components and provider metadata;
- resolved action sources and immutable action artifacts;
- compiled action components or other execution artifacts;
- compiler outputs such as canonical IR snapshots and execution bundles;
- runtime and toolchain artifacts required by compatibility backends;
- provider schemas and safely cacheable resolution metadata.

**Correctness requirement:** derived-object keys include all inputs that can affect output, such as
source digest, provider identity and version, compiler version, target, configuration, feature set,
and relevant policy version. A cached result must never be reused merely because two repositories
have the same filename.

**Security boundary:** secrets, credentials, raw secret-bearing event payloads, mutable run state,
and unredacted logs are not stored in the shared content-addressed cache. Verified and unverified
artifacts occupy distinct trust states and cannot alias.

**Required operations:** inspect, verify, garbage-collect, repair, and explain why an object is
retained. Installation and writes are staged and atomic. Repository pins act as roots for retention
and reproducibility; cache deletion must not silently change the selected version.

### D-014 — Local cache only for the MVP

**Decision:** the MVP implements a per-user, filesystem-backed cache shared by local repositories.
Remote, team, and cloud cache services are deferred until the local content store proves its
correctness, locking, integrity verification, garbage collection, repair, and trust separation.

**Future-proofing boundary:** cache consumers depend on a narrow content-store abstraction rather
than filesystem paths. This preserves the option to add a remote backing store later without
requiring an MVP network protocol or distributed consistency model.

### D-015 — Tiered execution with WebAssembly preferred and compatibility fallbacks

**Decision:** the planner classifies workflow operations by execution requirements. Native
WebAssembly execution is preferred. When semantics or dependencies cannot run there, `wsr` selects
a compatible backend such as a JavaScript runtime or an OCI/container backend. D-024 selects Bun
for compatible GHA JavaScript actions; this does not select the system isolation substrate. Docker is avoided
when possible but remains available for workflows that genuinely require container semantics.

The tier system is capability-based rather than provider-based: the same workflow may contain
operations with different compatibility classifications. Each classification is visible during
inspection and planning.

**Resolved by D-016:** tier selection precedes side effects, with no automatic replay after
partial execution; jobs use supervision with separate step environments.

**Unresolved:**

- the exact MVP backends and whether OCI support ships in the first milestone;
- how requested operating-system and architecture labels map to local host, container, VM, or later
  remote runners.

**Feedback after initial job-promotion proposal:** promoting every step to the strongest backend
required by any step would unnecessarily widen privileges and reduce step isolation. The design
must distinguish a job's shared compatibility substrate from each step's least-privilege sandbox.
The replacement is a job supervisor plus ephemeral per-step environments.

### D-016 — Job supervisor with least-privilege per-step environments

**Decision:** the job is a controlled state and lifecycle boundary, not a single execution tier.
Every step is classified before execution, receives its own least-privilege environment, executes
once, exports permitted state through host-mediated channels, and is destroyed. A step requiring
OCI does not promote unrelated steps to OCI.

The job supervisor owns the workspace state, environment and path updates, step and job outputs,
toolchain state where required, services, cancellation, and timeouts. It exposes only the relevant
views and capabilities to each step environment.

**State rule:** step isolation applies to processes, secrets, capabilities, scratch space, and
unshared filesystem or network access. Workflow-declared shared state remains observable by later
steps. Changes cross the boundary through explicit mounts, snapshots/diffs, environment files,
output channels, artifact operations, or other audited host interfaces.

**Fallback rule:** tier selection completes before a side-effecting step begins. `wsr` does not
automatically replay a partially executed step in a more permissive backend.
[D-036](#d-036--execute-jobs-through-wsr-run-next) temporarily relaxes per-step environments for `wsr run`.

**Platform constraint:** Linux containers share a Linux kernel and can provide different Linux
userlands, but they do not provide faithful Windows or macOS execution. True cross-OS matrices
require matching native hosts, virtual machines where legally and technically available, or later
remote runners.

### D-017 — Independent local execution and optional integrations

**Decision, refined November 5, 2026:** WSR owns local workflow execution without GitHub
registration, scheduling, or control-plane availability. Existing GHA workflows are source inputs.
With all required inputs cached and a workload that needs no external services, execution can
proceed disconnected. Default approved acquisition fills missing cache objects as ordinary progress.
YAML edits alone produce no warning or notification. D-027 owns exact cache/offline behavior.

Running the same engine inside GitHub Actions and publishing results to GitHub are optional
integrations. Reporting outages must preserve local execution results. Remote CI hosting and
worker fleets remain separate later scope. Attestation trust and publication are specified
separately from execution under D-030.

This refines the earlier local-then-hosted delivery order. Local execution independence is the
core requirement; GitHub reuse does not gate it. Wrapper selection, credentials, reporting,
cancellation ownership and recursion prevention remain open integration contracts.

### D-018 — Component Model as a core security boundary

**Decision:** the WebAssembly Component Model is central to the product's deny-by-default
execution model, not merely an optional performance optimization. Concrete runtimes, WASI
versions, and the initial system compatibility backend remain open choices.

**Architectural consequence:** components interact with the outside world through explicit,
typed imports. Under the default policy, the host supplies no ambient filesystem, network, environment, credential,
secret, or native-process authority. Requested capabilities are granted only within policy
authorized by the machine owner or CI administrator; an untrusted workflow cannot authorize
itself. Grants must also account for composed components and authority passed between them.

**Security scope:** the Component Model defines interfaces; the runtime and host must enforce
the restrictions. A broadly privileged host function can undermine the intended boundary.
Component containment does not automatically constrain a native process launched by the host,
and signatures or content digests do not establish that a component is safe.

**Compatibility consequence:** shell commands, existing JavaScript actions, compilers, and
package managers are not assumed to become components automatically. Their execution requires
a separately defined security contract. A component wrapping a native command must not be
reported as giving that command component-level containment.

**Validation requirement:** security claims require negative tests demonstrating denied access
as well as positive tests demonstrating authorized operations. The contract must cover resources,
state shared between steps, and secrets in addition to typed interface compatibility.

**References:** [Component Model interfaces and composition][component-model];
[WebAssembly sandboxing and WASI capabilities][wasmtime-security]. These establish the design
mechanisms, not verification of WSR's unimplemented host.

[component-model]: https://component-model.bytecodealliance.org/design/why-component-model.html
[wasmtime-security]: https://docs.wasmtime.dev/security.html

### D-019 — Isolated system execution with explicit grants and fail-closed admission

**Decision:** ordinary shell steps and native tools may execute through an isolated system
backend with explicit capability grants. If the selected backend cannot enforce the required
restrictions, WSR rejects execution. A component-only launch and an unrestricted native mode
are not the selected default contract. D-022 adds an explicitly authorized broad-access profile;
it does not authorize an automatic downgrade when this default contract cannot be enforced.

**Admission rule:** the planner matches required OS/architecture, job-state semantics, isolation,
and requested capabilities against the backend's enforced capabilities. Policy authorizes grants;
the backend must enforce the remaining denials. A missing enforcement feature is an actionable
diagnostic, not an implicit permission grant or downgrade. Unsupported steps block admission of
the selected execution plan before repository-controlled code runs.

**Enforcement scope:** filesystem views and writable paths, networking, environment and secrets,
processes and descendants, host/daemon access, and resource/lifecycle limits must be specified.
Clearing environment variables, setting a working directory, or wrapping a command in a component
does not establish this isolation. Containers or VMs are implementation candidates, not evidence
that a particular configuration satisfies the contract.

**Job state:** D-016 still applies. Shared workspace, tools, outputs, and services have explicit
lifetimes and access rules; a grant to one step does not automatically authorize later steps.
Shared files can carry malicious state, so process isolation alone does not establish independent
trust between steps.

**Validation requirement:** test permitted operations and attempts to access ungranted files,
network endpoints, credentials, processes, and host interfaces. Verify descendant cleanup on
timeout/cancellation and rejection when an enforcement capability is unavailable. Document the
tested platform/backend combinations and their residual trust assumptions.

**Still unresolved:** concrete backend, policy/grant format, and enforceable resource and network
restrictions. Initial execution platforms are resolved by D-020; the threat model by D-021.
[D-036](#d-036--execute-jobs-through-wsr-run-next) temporarily relaxes per-step grants for `wsr run`.

### D-020 — Linux jobs from macOS and Linux machines first

**Decision:** the first release supports local development on macOS and Linux machines while
executing Linux jobs. Native macOS and Windows jobs are deferred.

**Architectural consequence:** the CLI host OS and a job's execution OS are distinct. On macOS,
Linux system jobs require a VM-backed Linux environment. On Linux, the concrete isolation backend
remains to be selected under D-019. The Component Model's security contract still governs
component operations regardless of the CLI host OS.

**Compatibility rule:** a Linux environment does not satisfy a workflow requesting native macOS
or Windows behavior. Unsupported platform requirements must be diagnosed rather than silently
rewritten as Linux jobs.

[D-038](#d-038--versioned-ubuntu-runner-images) sets the Ubuntu architecture and emulation policy.

**Still unresolved:** qualification of host/job CPU combinations, VM/container
runtime selection, environment provisioning, image/toolchain identity, and enforcement parity
between macOS-hosted and Linux-hosted execution. Linux OS support alone does not establish
equivalence to GitHub's hosted runner images.

### D-021 — Malicious workloads on a single-user machine

**Decision:** the first release assumes repository code, workflow definitions, third-party
actions, dependencies, and build scripts may deliberately attempt to steal credentials or
access resources outside their grants. The initial deployment is a single-user machine;
hostile multi-tenant remote execution is deferred.

**Protected assets:** host files and credentials outside grants, host services and runtime control
interfaces, WSR policy and enforcement state, other runs' private state, and machine availability
within declared resource limits. All inputs originating from a workload, including paths,
archives, logs, artifacts, and claimed results, must be treated as untrusted at host boundaries.

**Authority rule:** a workload cannot change the owner-approved policy, turn its capability
requests into grants, acquire inherited host credentials, or silently widen a denied capability.
Trust in a source repository or a component signature does not bypass enforcement.

**Security limits:** granted access remains access. A malicious operation that legitimately
receives source data and an outbound channel may leak that data; an endpoint allowlist alone
does not prevent this. WSR cannot establish truthful test results or trustworthy artifacts merely
by containing the program that produces them. The design must document trusted host/runtime
components, shared-state risks, authorized data flows, and residual vulnerability assumptions.

**Validation requirement:** use adversarial fixtures, not only accidental permission failures.
Include host-file and credential probes, attempts to reach host services or control sockets,
path/symlink/archive traversal, poisoned shared state, resource exhaustion, and descendant
processes surviving termination. Reject unsupported enforcement requirements before execution.

**Still unresolved:** the outer isolation boundary for system jobs, boundary lifecycle and reuse,
and whether a dedicated CI environment can satisfy that boundary without another nested VM.
[D-036](#d-036--execute-jobs-through-wsr-run-next) is a temporary exception that does not meet this contract.

### D-022 — Explicit broad-access compatibility profile

**Decision:** retain deny-by-default execution as the default while offering an explicit opt-in
profile or wildcard parameter for broad runner access. This supports workflows that need more
authority than the default policy allows. Exact syntax and wildcard scope remain unresolved.

**Authority rule:** the machine owner or CI administrator authorizes this profile through a trusted
invocation or policy. A workflow may request it but cannot enable it merely by editing repository
configuration. A permission denial or backend failure must not activate it automatically.

**Proposed scope, awaiting confirmation:** full workload access inside the managed Linux runner
environment, while preserving the boundary to the personal host and WSR's policy/control
interfaces. Credentials remain those explicitly provisioned for the execution; a wildcard does
not discover host credentials, grant GitHub token scopes, or bypass GitHub's secret-release rules.

**Security consequence:** the broad profile gives up the narrower least-privilege guarantees
within its authorized scope. Reports must identify the effective profile and grants. The default
profile's malicious-workload containment claims must not be attributed to a broader grant set.
Remaining restrictions, including any retained outer boundary, still require enforcement.

**Compatibility limit:** broader permissions remove permission-related barriers; they do not
implement missing action protocols, expressions, OS/toolchain behavior, or GitHub-hosted services.
Component imports also remain limited to implemented host interfaces. A wildcard is not a promise
of complete GitHub Actions compatibility or automatic conversion of native programs to components.

**Validation requirement:** prove the default still denies broad access, repository input cannot
self-enable the profile, activation stays within its declared scope, and the effective grants
are reported. Compatibility tests remain separate from permission-grant tests.

**Still unresolved:** wildcard scope, parameter/profile naming, activation granularity (step,
job, or selected pipeline), and the outer isolation decision in Q-020.

### D-023 — Root TOML configuration and repository defaults

**Decision:** `wsr init` creates `wsr.toml` at the repository root. This is the repository-owned
configuration for parameters, configured providers, the primary provider, workflow discovery,
and sensible invocation defaults. GitHub Actions is the primary provider in a newly initialized
configuration; other providers may be configured and explicitly selected. Local execution remains
the default product path. Existing configuration and provider pins must be preserved on reinitialization.

**Resolution rule:** explicit invocation options override applicable `wsr.toml` settings;
repository settings override documented built-in defaults. Provider/target options in the CLI
proposal are overrides, not arguments that users must repeat for each command. A workflow provider
interprets source syntax; an execution destination selects local execution or a hosted integration.
Selecting a provider does not by itself select a remote destination.

**Trust boundary:** repository parameters, defaults, and capability requests do not authorize
access. Trusted owner or CI-administrator policy remains authoritative, including approval of
third-party providers and broad-access profiles. Raw secret values are not repository configuration.
Effective settings and their sources should be explainable without revealing secrets.

**Current status:** configuration loading/generation is not implemented; `init` still returns the
standard placeholder diagnostic. The preserved prototype's `wsr.json` is historical work, not the
selected configuration format. This decision does not authorize restoring that prototype.

**Still unresolved:** exact TOML keys and schema versioning, parameter types and binding,
provider pin/lock schema and location, environment-variable overrides, trusted policy location,
credential provisioning, and the CLI structure for inspecting or changing configuration.

### D-024 — GHA compatibility through Bun

**Decision (2026-11-01):** retain the provider adapter and provider-neutral core. GitHub Actions
compatibility design lives in [wsr-gha](../provider/gha/README.md). Use Bun as the intended runtime
for compatible GHA JavaScript actions inside the separately isolated system backend. The provider
lowers source semantics and explicit execution requirements; core planning, authorization, supervision,
and backend enforcement remain shared. Provider compilation does not execute actions.

**Execution model:** prefer compatible component artifacts where available; use Bun for qualified
JavaScript actions and explicit shell/tool/container paths for their respective requirements. This
is not a fixed three-tier ladder. QuickJS is not required. No native Node fallback is selected, and
no JavaScript-to-Wasm conversion or universal Node compatibility is assumed. Backend selection
precedes side effects; failures never trigger automatic replay with broader grants.

**State:** D-016 remains authoritative. The provider owns GHA environment/output/action-state
semantics; the supervisor owns shared workspace and resource lifetimes. No overlay/VFS mechanism
is selected. Bun and descendants require system isolation; Bun is not a sandbox boundary.

**Open:** Bun version and provisioning/integrity, initial API/action subset, optional executable
bundling, lifecycle and command-protocol lowering, canonical requirements/extension admission,
component artifact mapping, system/container substrate, and precise state/failure semantics.
A selected runtime family does not settle its backend or prove compatibility.

**Pre-alpha status:** GHA JavaScript action and Bun execution remain unimplemented; `wsr run FILE --job ID` runs a restricted literal shell job (D-036). These documents may change by commit;
they do not freeze APIs or serialized contracts. Record subsequent decisions here and update the
provider contract and evidence together. See [GHA validation](../provider/gha/validation.md).

### D-025 — Verified tool preflight before workflow execution

**Decision:** after provider compilation, WSR inventories statically identifiable commands,
action runtimes, declared tool versions and system/library dependencies for the selected job
OS and CPU architecture. Before any workflow-controlled step executes, host provisioning
resolves those requirements against supported tools, verifies eligible immutable cached
packages, and fetches approved missing packages with their dependency closure. Downloads are
staged, verified under trusted source/integrity policy and published atomically. The job receives
a controlled tool view and PATH. Record exact package, dependency, target and verification identities.

Known unsupported tools, incompatible versions/targets, unverifiable packages or denied
acquisition reject the selected workflow invocation before execution, with source-linked
diagnostics and remediation. Cache presence grants no execution authority. Cache provenance,
allowed sources, retention and quotas are controlled separately from step execution grants.

Preflight is an internal plan phase with visible progress/failures. It preserves original
workflow step identities, ordering, conditions and outputs. Setup actions retain their declared
effects and requested versions. Provider compilation remains free of workload execution.

**Discovery limits:** arbitrary scripts and dynamic commands cannot be completely inventoried
by parsing YAML alone. Unresolved external tool requirements need an explicit supported declaration
or resolution contract before admission; the initial subset must reject unresolved requirements
rather than claim complete discovery. Executables produced by workflow build/setup steps require
an explicit execution policy and are not automatically unsupported catalog tools. No automatic
installation/replay follows a failed side-effecting command. Exact interfaces remain open.
December 29, 2026: once the switch in D-036's December 29 amendment merges, for `wsr run` in the pinned Ubuntu
guest the image is the declared tool inventory and an unresolved command fails in the guest. Provisioning is unchanged.
The [D-036 amendment](#december-29-2026-amendment--general-literal-scripts-in-the-ubuntu-guest) also sets the policy for files a job creates or copies there.

**Initial admission boundary:** requirements dependent on unavailable job/step outputs are
rejected before any workload executes unless all possible required tools/targets can be resolved
and authorized in advance. Runtime selection among already admitted alternatives is allowed only
under a defined supported contract. Staged admission that discovers new external requirements
after earlier jobs execute is a future proposal, not the initial preflight guarantee.

**Baseline proposal:** evaluate a pinned subset of uutils/coreutils as bundled runner tools,
qualified per command against required GNU/GHA behavior. Shells, Git, curl and other tool families
need separate provisioning. Bundled tools remain subject to execution policy. Package/catalog
format, dependency resolver, baseline subset and packaging remain undecided.

**GHA reference:** consult the [runner image index](https://github.com/actions/runner-images#available-images)
and [Ubuntu 24.04 inventory](https://github.com/actions/runner-images/blob/main/images/ubuntu/Ubuntu2404-Readme.md).
Moving labels such as ubuntu-latest require recording the resolved image release and architecture.
Inventory entries inform compatibility work; supported packages still require qualification.

**Validation:** cover verified cache hits, approved misses, corrupt-package rejection, complete
dependency resolution, target/version mismatches, and unsupported/unresolved-tool rejection
before any workload step executes. Verify preservation of setup-action and step/output semantics.
This decision is planned behavior; provisioning remains unimplemented.

### D-026 — Repository observability and shared resource monitoring

**Decision:** logs, events and attributed resource metrics carry repository/workflow/run/job/step
identities and repository access boundaries. A separate device monitor measures shared capacity
and pressure. Cross-repository correlation requires explicit owner visibility policy. Record
resource budgets, queue waits and their admission reasons alongside CPU, RAM and available
I/O/process measurements, with scope, units and sampling gaps. Separate observed contention
from inferred causes and avoid double counting shared runtime/VM measurements.

See [Observability](../observability/README.md) for collection diagrams, a synthetic two-repository
resource timeline, privacy/retention requirements and acceptance gates. Storage, collectors,
sampling, UI and export mechanisms remain open. This is planned behavior, not implementation.

### D-027 — Cached execution and routine acquisition

**Decision:** normal invocations reuse verified exact pinned objects without an upstream
availability check. Approved missing providers, actions, tools and dependencies are fetched and
verified automatically. Changed YAML invalidates affected derived plans and resolves new
requirements through the same path. Downloads are progress; unsupported requirements, unavailable
objects, acquisition failures, integrity failures or denied access are actionable diagnostics.
Distinguish network/authentication/rate-limit failures from confirmed upstream unavailability.

Offline execution reuses inputs and executes jobs again; it does not restore prior test success.
When acquisition is disabled, a missing required object blocks admission with preparation guidance.
Workload-required network services remain dependencies. Offline CLI syntax remains open.

A matching verified cached action can execute after upstream deletion. Retained repository pins
root objects for normal cache collection. Explicit forced removal may break future offline runs
and must explain that consequence. Upgrades are explicit; never replace a missing pin silently.
Known local revocations override cache eligibility. Any freshness requirement for remote revocation
information is explicit policy, with offline freshness recorded. No continuous monitoring is required.

### D-028 — Device scheduling and repository isolation

**Decision:** ready jobs across repositories are subject to one global admission policy. The
job-count policy (max-jobs) is superseded by D-032's memory budget: concurrency follows from the
memory the user allows, not from a configured count. Dependency-blocked jobs are distinct from ready queued jobs.
Platform, policy and resource admission still apply. Record queue reasons for observability.
Completion/cancellation releases its admitted memory after supervised cleanup; exact admission and crash
reconciliation contracts must be settled before implementation.

Scheduling chooses eligible jobs; dispatch allocates a qualified environment and starts their
supervisors. Shared cached packages do not imply shared mutable workspaces, credentials or logs.
An optional per-user coordinator/daemon, foreground ownership, fairness, persistence, resource
budget policy and IPC authentication remain proposals requiring contracts. Core workflow semantics
must be shared between modes. This decision does not prescribe time-slicing or job preemption.

### D-029 — Runner profiles, package catalogs and repository metadata

**Direction:** separate runner environment descriptions from package acquisition metadata. A
runner profile describes target platform/ABI, defaults, tools, environment and execution facilities.
A package describes exact identity, sources, verification, dependencies and activation. Custom
company profiles/tools remain subject to trusted policy. No automatic recompilation of actions is
selected. uutils remains an evaluated baseline proposal under D-025.

**Open schema proposals:** maintained TOML profiles, generated JSON resolved manifests, inheritance,
profile references in wsr.toml and committed pins under .wsr with ignored local state. No field
names, lockfile location or profile serialization are approved by these examples. Proposed init
behavior resolves/pins small manifests; run provisions only required tools. D-010 provider
bootstrap remains applicable, including uninitialized invocations. See the config and provisioning
guides for responsibilities and outstanding decisions.

### D-030 — Local evidence and optional attestations/reporting

**Direction:** collect local results and input/environment/artifact identities independently of
external publication. Signing/attestation and GitHub connectors are optional capabilities. Preserve
local results during reporting outages and expose publication status separately from execution.
Attestations bind a signer to claims; trust, truthful execution, key protection and verification
require explicit contracts. Attestations do not automatically satisfy GitHub required checks.

Attestation format, signer trust policy, key custody, queue/retry persistence, remote API mapping
and receiver configuration remain open. Workloads cannot access signing keys or invent authoritative
host evidence. Only explicit user-configured connectors may publish externally.

### D-031 — Temporary built-in compiler for local inspection

**Decision (November 6, 2026):** the owner authorized option 1 of the inspection prerequisite
review: temporarily link the GHA compiler into the host for explicit local-file inspection.
This is a scoped exception to the Component-only activation path in D-007/D-009/D-010, not a
replacement of the target architecture. It grants no execution rights. See D-035 for the later preview scope and
[D-036](#d-036--execute-jobs-through-wsr-run-next) for a temporary exception.

Keep parsing and validation in `wsr-gha`, temporary GHA-derived source summaries in `wsr-types` (D-033), and
file IO/rendering in the CLI host. Do not reinterpret legacy `WorkflowIR` as the accepted model.
These summaries are not executable plans or a stable serialized protocol. Reject unsupported
inputs explicitly; do not infer execution compatibility from a successful inspection.

The compiler and its acceptance fixtures must be reusable when packaged as a signed Component.
Component migration still requires WIT, trust, identity/pinning and resource-limit contracts.
Inspection through this temporary path does not load repository configuration, bootstrap providers,
fetch actions/tools, execute repository commands or mutate repository state.

### D-032 — Memory-budgeted job concurrency aligned with `ubuntu-slim`

**Decision (November 13, 2026):** the owner sets one total memory budget for jobs instead of a
parallel job count. The default and minimum budget match GitHub's `ubuntu-slim` runner (5 GB, one
job at a time). Larger budgets admit as many concurrent jobs as fit; larger runner profiles (D-029)
may be added later.

Each job has a 5 GB ceiling matching `ubuntu-slim`. The ceiling is a limit, not a reservation:
nothing is set aside up front. A job is admitted when its expected use fits in the remaining
budget; expected use is the measured peak from earlier runs (D-026) or a small default for a first
run. The budget is a hard limit across running jobs. Under memory pressure, admission holds new jobs;
if the budget is exceeded, the most recently started job is stopped, requeued and reported. A job
exceeding its own ceiling is stopped alone. Count guest memory and virtualization overhead across all concurrent jobs
against the same budget (D-035).

WSR imposes no workflow file-size limit. A workflow file over GitHub's documented 500 KB limit
produces a warning that GitHub would not run it; inspection continues. Local inspection measured about
6× the file size plus 5 MB of memory, inside the same budget; serde_yaml rejects alias-expansion bombs.

Enforcement requires the isolation backend selected under Q-020. Until then these are documented
targets, not guarantees. Exact admission defaults, accounting and crash reconciliation remain open.

### D-033 — GHA-derived inspection summaries stay temporarily in `wsr-types`

**Decision (November 13, 2026):** DR-002 option 1. The D-031 inspection types in
`wsr_types::inspection` (manual triggers, dispatch input types, run-name, the `${{` fence) are
labelled temporary GHA-derived source summaries, not provider-neutral model types. Further D-031
inspection fields may be added there under the same label. The neutral model is settled with
queue items 7 and 9 (canonical IR stability and source/translation stages); this decision does not
freeze these types as canonical IR.

### D-034 — Roadmap Gate 1 split

**Decision (November 13, 2026):** DR-004 option 1. Gate 1 splits into 1a, D-031 static inspection,
which can be completed and verified independently, and 1b, Component compilation and planning, which
depends on the pin schema, the canonical-IR boundary and the Component host contract.

### D-035 — From inspection to local execution

**Decision (December 12, 2026):** accept DR-005 option 1. Gate 1a closes on the
[verified static contract](status.md). Maintain the [field inventory](../cli/README.md)
as support changes. Full GHA coverage remains open.

Extend D-031 only for an explicit local file with `wsr run --dry-run`. Render a deterministic
dependency preview from validated literal job IDs and needs. Label it static, reject unsupported
semantics explicitly and never print scripts or resolve actions, secrets or tools. This preview
cannot authorize execution or satisfy Gate 1b. Skip repository configuration and bootstrap.
Reject event selection, GHA output, verbose mode and approval flags for this initial preview.
Explicitly identify unevaluated conditions, matrices and calls or reject them.

For Gate 1b, pin provider identity, exact version, artifact digest and protocol version per
repository under D-010. Keep source syntax in the provider. A versioned Component interface
accepts source bytes and returns diagnostics or a provider-neutral job graph with dependencies,
ordered steps and capability requests. The host validates the graph and grants before scheduling.
Keep this contract internal until compatibility tests cover version and digest mismatches.

Target Linux jobs on Linux and macOS first. Require a VM boundary on developer hosts. Prefer a minimal disposable Linux
guest per job, with OCI containers inside when the workflow requires them. Use a full VM for
guest requirements a minimal image cannot satisfy. Fail closed when isolation is unavailable.
Enforce per-step grants inside the guest. Never expose the host Docker socket or daemon.
Reject CPU mismatches until emulation is qualified. For Ubuntu, [D-038](#d-038--versioned-ubuntu-runner-images)
also permits a user to select a qualified native ARM64 profile explicitly. Record that substitution
as an ARM64 run. D-036 still refuses mismatches during the initial launcher milestone.
Measure cold start, warm start, peak memory and parallel job throughput before enabling reuse.
Never share writable guest state across jobs. These are design choices pending implementation.
[D-036](#d-036--execute-jobs-through-wsr-run-next) sets the delivery order, lets the built-in compiler supply the
first executable plan, and temporarily relaxes per-step grants for `wsr run`.

### D-036 — Execute jobs through `wsr run` next

**Decision (December 19, 2026):** the next deliveries make `wsr run FILE --job ID` execute one job in one
disposable Linux VM. A supported literal `sh` job now runs on Apple silicon, but the acceptance table below is
not yet passed in full. Pause new dry-run flags and new
[guest smoke](../sandbox/README.md#current-scaffold) modes unless they unblock this path or fix a defect.
This refines D-035 and keeps its VM boundary. For this path only, it supersedes D-031's "no execution rights"
and D-035's rule that the preview cannot authorize execution: the built-in compiler may supply the literal plan
until Gate 1b provides a Component. It does not satisfy Gate 1b.

**Why:** the preview already extracts ordered scripts and the smoke already runs them in a guest, but only
through a shell harness and for one committed workflow. More flags or modes would not close that gap.
At commit b14c29d, on an Apple M4 Max with macOS 27.3 and caches already present, five `workflow` runs took
about 0.20 to 0.23 s from starting the VM helper to a stopped guest. Whole `run.sh job` runs took 2.2 to 2.3 s,
and 3.6 s the first time; that includes compiling the Swift helper (about 0.4 s) and a fixed 1 s sleep. Cold page cache,
memory, parallel jobs, Linux hosts and other runners were not measured, so this supports no comparison.

**Scope of the first version:**

- Input is the existing literal-plan subset: one job without `needs`, up to 8 literal `sh` steps and at most 1 MiB of
  decoded script text in total. Execution requires exactly one `--job`; none, several or an unknown ID is refused
  before boot. `--job` in the preview also selects prerequisites; execution refuses them until jobs can run in order.
- The overall deadline is 5 minutes from VM start, plus at most 10 s for teardown. A declared `timeout-minutes`
  above 5 is refused before boot; a lower one replaces the deadline. `wsr` enforces it by killing the helper;
  the helper's own watchdog, the deadline rounded up to whole seconds plus 5 s, is only a backstop if `wsr` dies.
- Each step may write up to 64 KiB to stdout and another 64 KiB to stderr. More fails the job. Finished steps' logs are
  still printed, the error names the step, and none of that step's output is shown. The same holds
  when a signal kills a later step's shell; the accepted commands are not known to cause this. Setup failures still lose all logs.
- Each job gets a new VM. Add warm VMs or snapshots only if the measurements D-035 requires show a need.
- The guest architecture must match the host. Apple silicon therefore runs `ubuntu-24.04-arm` jobs and refuses
  `ubuntu-24.04`. The guest is BusyBox on a pinned kernel, not GitHub's Ubuntu image; the output says so.
- Per the December 20 owner decision, the first eligible `wsr run` prepares the guest automatically after
  validating the job and host. Previews stay offline. Kernel, userland and PID 1 are pinned by SHA-256.
  `wsr-sandbox` commits a prebuilt PID 1 with its pin, so preparing a guest needs no compiler; the smoke's
  `test.sh` audits it by rebuilding `init.c`, so far on one Mac only. Rejected: building with `zig` on each
  host (a toolchain for every user), a release asset (another download and release step) and a no-libc Rust
  rewrite (new unsafe code for the same result). `BASE_IMAGE_SHA256` pins the base image as a whole. Missing
  files trigger downloads from fixed upstream URLs. Verified cached files work offline.
- Unsupported syntax, hosts or architectures, setup failures and altered assets are refused before boot. Nothing
  ever falls back to running on the host.
- Every run prints that execution is experimental, isolation is unproven and only trusted workflows should be
  run. The guest gets no network, host files, environment or
  credentials. Steps share one guest and one uid, so until gate 3 passes this is a temporary exception to
  per-step environments and grants (D-016, D-019, D-035) and does not meet D-021's malicious-workload contract.
  A step can interfere with later steps and their results. The VM boundary, the lack of network, host files and
  credentials, and refusal instead of host fallback are not relaxed. The owner's explicit `wsr run` invocation
  is the authorization; a workflow cannot enable this. Until
  [roadmap gate 3](roadmap.md#3-prove-isolated-linux-system-execution) passes, run only workflows you trust:
  booting a VM does not prove isolation.

**Backend boundary:** `wsr-sandbox` takes a prepared guest, ordered scripts and limits, and returns one result
per started step. The engine owns the plan and passes scripts in; no GHA or hypervisor type crosses the boundary.
The macOS backend uses Virtualization.framework through a separate helper process that alone holds the
virtualization entitlement.

| Alternative | Tradeoff and migration cost |
| --- | --- |
| Separate signed helper (chosen for macOS) | Reuses the smoke's small Swift program, ad hoc signed. A helper crash cannot take down `wsr`. It adds a private protocol and a second file to build, sign and find; `cargo install` does not do that. |
| Rust bindings inside `wsr` | One process and no protocol, but `wsr` itself needs the entitlement, so every `cargo install` must be signed again afterwards. It also adds unsafe bindings and Apple's run loop. The boundary lets us switch later by replacing only the macOS backend. |
| Keep growing the smoke | No migration now, but each feature is written in shell first and again in Rust later. |
| Warm VMs or snapshots | Could save part of a boot that already takes about 0.2 s, at the cost of state shared between jobs. |
| Linux containers, or no VM | Simpler on Linux, but rejected by D-035 on developer machines. |

On Linux the same boundary will sit on KVM. Cloud Hypervisor, Firecracker, QEMU and libkrun are candidates; none
has been tried, so the choice stays open. It must boot pinned assets without root or Docker and return the same
per-step results. Until then `wsr run` refuses Linux hosts. How releases ship and sign the macOS helper is also open.

**Acceptance (planned behavior):** on an ARM64 Mac without Docker installed, with assets prepared and networking
off. Only the `pass` and `fail` jobs are also run once on GitHub's `ubuntu-24.04-arm` as the reference. Fixtures still
use only `sh` builtins.

| Command | Required result |
| --- | --- |
| `wsr run FIXTURE --job pass` | Exit 0. Each step's stdout and stderr match the reference text. |
| `wsr run FIXTURE --job fail` | Step 2 exits 29: steps 1 and 2 show their logs, step 3 never starts, stderr names step 2 and code 29, and `wsr` exits 1. |
| `wsr run FIXTURE --job hang` | Exit 1 with the reason within 5 minutes plus the 10 s teardown allowance, never success; no helper or VM remains. |
| `wsr run FIXTURE --job timeout` (`timeout-minutes: 1`, never ends) | Exit 1 naming the timeout, within 1 minute plus the teardown allowance; no helper or VM remains. |
| `wsr run FIXTURE --job overflow` | A step writes past the log cap: exit 1 with a reason naming the log cap, even when the shell itself is killed by the limit; never success; no helper or VM remains. |
| `wsr run FIXTURE --job boundary`, with a marker variable set in the host environment | Exit 0. The step finds the marker unset. Stderr carries the experimental and BusyBox notices. A test of the helper's VM configuration finds no network, shared-directory or disk device. |
| Altered asset, failed acquisition on cache miss, missing helper, `needs`, 9 steps, unsupported syntax, no, several or an unknown `--job`, `timeout-minutes` above 5 | Exit 1 with a specific error, before any VM starts and with no step output. |
| `ubuntu-24.04` (its own file) | Same refusal. The decoder rejects a whole file containing another label, so this case cannot share a file. |
| Linux host, checked on a Linux host | Same refusal, until a Linux backend exists. |

Step stdout goes to `wsr` stdout and step stderr to `wsr` stderr. WSR's own messages go to stderr with a fixed
prefix and are excluded from the comparison. Results keep the streams apart, so their relative order is not
compared with GitHub's merged log.

**Gaps after that, in order:**

1. Done: keep the logs of finished steps when a later step ends by a signal (WSR-19). The raised 64 KiB
   per-stream limit lets all eight steps fill both streams within 1 MiB of logs plus eight frame headers.
2. A writable workspace shared by the job's steps.
3. `env`, `GITHUB_ENV` and outputs.
4. `bash` and a fuller userland, then more steps and `needs`.
5. Network access, only with an explicit grant and after gate 3.

Processes left running between steps are not a compatibility gap: GitHub's runner cleans up leftover processes
it can still identify
[when the job ends, not between steps](https://github.com/actions/runner/blob/55f52e57985ab40b2bce0e5747564787525abaae/src/Runner.Worker/JobExtension.cs#L891-L939).
They do conflict with D-016, which must be reconciled before gate 3.

**December 20 amendment (WSR-05, WSR-07) — admission before boot**

D-025 requires resolution before execution. For the first launcher, admit only a small
language of literal commands implemented by the pinned guest shell. This narrows D-036
execution input without changing the literal plan, offline previews or the separate smoke
harness. It grants no exception to D-019 or D-025 beyond the temporary job boundary above.
For the Ubuntu guest, the December 29, 2026 amendment below replaced this command list with its switch (delivery step 6).
Read the rest of this amendment as history.

Check every decoded script in the selected job before cache access, acquisition or boot.
Accept the whole script or refuse the job. Never run a shell to classify input. Start with
this grammar, matching bytes from beginning to end, including the last line without LF:

- Split on LF. Ignore leading and trailing ASCII spaces and tabs on each line. Skip empty
  lines. Require at least one command per script.
- A command is exactly `true`, `false`, `exit N` or `echo TEXT` (see also the December 27
  and 28 refinements below), with one ASCII space between words. N is canonical unsigned decimal from 0 through 255.
- TEXT is one or more ASCII letters, digits, spaces, underscores, periods or hyphens,
  starting with a letter or digit and ending with a non-space. Allow one optional literal
  suffix ` >&2` on echo only. No quoting (but see the December 24 refinement below),
  escapes, expansions, comments (but see the December 27 refinement below), CR or other bytes.
  Pass accepted scripts unchanged. Verify the four builtins against the pinned shell before
  enabling launch. Do not resolve commands through host PATH.
- December 24, 2026 refinement: TEXT may instead be one whole quoted word, still with the
  optional ` >&2` outside it. `"Q"` allows printable ASCII except `"`, `$`, backtick and
  backslash; `'Q'` allows printable ASCII except `'` and backslash. Q is non-empty, on one
  line, with nothing before or after the quotes. One quoted word has no expansion, so the
  check still needs no shell parser. Backslash stays refused because dash's `echo` expands
  escapes and BusyBox's does not. Q may not start with `-`, since echo options differ.
  Q may not start with `::` after spaces or contain `##[`: GitHub's runner reads those as
  workflow commands, which WSR does not implement.
- December 27, 2026 refinement: a whole-line comment is accepted. After the trim, its first
  byte is `#`, and every byte is a tab or printable ASCII; any other byte refuses the job.
  A comment is not a command, so a script needs at least one command besides comments. A
  comment on the same line as a command stays refused. The shell discards a comment to the end
  of its line with no expansion, and the bytes stay restricted. A trailing backslash does not
  join the next line, so the next line still runs. Scripts are still passed unchanged.
- December 27, 2026 refinement: the line `export -p`, exactly, is accepted; nothing else beginning
  with `export`. The `boundary` row of the acceptance table needs a command that shows the guest's
  environment. It is a shell builtin with fixed text, no operands and nothing to expand, so it
  starts no program and needs no parser. Its output differs from GitHub, which sets many more
  variables; this shows what the guest has, not what GitHub's runner has. `echo "$NAME"` was
  rejected: a variable GitHub sets but WSR does not would silently print empty.
- December 27, 2026 refinement: accept exactly `while :; do :; done` after the usual trim.
  The `hang` and `timeout` rows need a step that runs until WSR stops it. The loop uses only
  shell keywords and the `:` builtin. It starts no program and has nothing to expand. The same
  `sh` syntax loops on GitHub. Keep checking any lines after it. The refusal text omits the
  loop because it is only useful for testing time limits. Keep `sleep N` refused because the
  pinned guest has no `sleep` command. Adding it would require an image change. (Replaced by the
  December 28 refinement below.)
- December 28, 2026 refinement: accept exactly `sleep N` after the usual trim, with one ASCII space
  and N canonical unsigned decimal from 0 through 300, the longest job deadline. Suffixes such as
  `1s`, fractions, `infinity`, leading zeros, signs, more operands, redirection, comments and
  `; cmd` stay refused. The base image gains one link, `bin/sleep` to `/bin/busybox`, as in
  Alpine; nothing else is added. Tradeoff: `sleep` is the first admitted command that is not a
  shell builtin or keyword. It resolves to the pinned BusyBox only through the fixed `PATH=/bin`.
  The image digest changes, so each machine downloads the Alpine archive (about 4 MB) once more.
- December 28, 2026 refinement: accept exactly `cat /etc/os-release`, `uname -m`, `id -u`, `id -un`,
  `ls --version` and `getconf GNU_LIBC_VERSION` after the usual trim, with no other operands, options, redirection,
  pipes, substitutions, comments or `; cmd`. Ubuntu milestone 2 needs evidence of the OS release, architecture, user,
  GNU tools and a dynamically linked glibc program. Unlike most earlier commands, these start programs from the
  pinned image through the fixed `PATH`, as `sleep` does. They take no variable operands, so nothing can expand to
  another command. General commands stay refused. Rejected: accepting arbitrary commands now, because D-025
  requires resolution before execution.

This deliberately rejects many valid GitHub scripts. Checking only the first word misses
substitutions and later commands. A general shell parser adds maintenance and still cannot
resolve arbitrary dynamic calls. A bounded linear scan needs no additional tool or process.
There is no plan or cache migration. Users can preview richer scripts and must simplify
them for initial execution. Expand the grammar only with reviewed resolution and guest
tests. Ubuntu images under D-038 still require their own tool qualification.

**Next CLI step (done; replaced below):** enforce this check in non-preview `wsr run FILE --job ID`. Test that
`echo ready`, `echo failed >&2`, `true`, `false` and `exit 29` reach setup. With an empty
cache, refuse `echo ready` followed by a later step containing `git status`, a second line
with an external command, `echo $(id)`, `echo ok; id`, `exit 256` and a NUL. Exit 1, identify
the job and one-based step without printing script contents, suggest the supported subset
and prove zero fetches and launches. A rejected command in an unselected independent job
must not veto the selection. Verify dry-run still works offline on the same input.

Then connect the helper for admitted pass/fail jobs. The December 27 refinements supply the
commands for the host marker and timeout cases. See [implementation status](status.md) for
the guest evidence.
A refusal or skipped fixture never counts as a successful guest test.

<a id="december-29-2026-amendment--general-literal-scripts-in-the-ubuntu-guest"></a>

**December 29, 2026 amendment — general literal scripts in the Ubuntu guest**

**Choice:** in the pinned Ubuntu Base 24.04.5 ARM64 guest (D-038), which `wsr run` now always uses, stop matching
scripts against the command list above. Pass every literal `sh` script that passes the checks below to the guest
unchanged. The pinned image is the job's declared tool inventory: a command it lacks fails inside the guest,
normally with exit 127, as on a GitHub runner that lacks the tool. For this guest only, this replaces the December
20 admission amendment and its refinements, and D-025's rule that unresolved tool requirements are refused before
execution. D-025 still governs everything WSR itself provisions: setup actions, toolchains, packages and downloads.
It took effect when the switch (delivery step 6) merged.

Unchanged: the literal plan and its shape refusals; offline previews; the decoder's `${{` and NUL refusals
(`crates/wsr-gha/src/literal.rs:301`); every other refusal before boot (job selection, `needs`, 8 steps, 1 MiB,
`timeout-minutes` above 5, host, label, helper, assets); the deadline and log limits; the experimental notice;
and the BusyBox smoke and `vm_boot` fixtures. This is no isolation claim: D-019 and D-021 stay unmet, and only
trusted workflows should run until gate 3 passes.

**Files created by job steps (WSR-29).** Decided December 29, 2026 under the owner's delegated technical
authority. Once the command-list switch merges, a `wsr run` job may execute files its own steps create or
copy, only inside the pinned Ubuntu guest, as UID 1001 under the same limits as any other step. Builds need
this. [GitHub's guide](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/add-scripts)
covers running checked-in scripts after `chmod`, not files a job creates.
Later steps trust the files earlier steps leave behind. After the switch, general scripts can run arbitrary code there
through `sh` or `perl` anyway. Mounting the root `noexec` would break builds, and permitted interpreters could still
evaluate file contents. Scanning scripts cannot reliably identify programs created at run time. D-025 still
governs everything WSR provisions. D-019 and D-021 remain unmet, so only trusted workflows should run.
This policy adds no migration cost.

**Why the guest can take general scripts.** Checked in code and opt-in tests on one Mac:

- The VM has two serial ports and no network, disk or shared-directory device (`crates/wsr-sandbox/helper/vm.swift:98-100`;
  `crates/wsr-sandbox/tests/vm_helper_config.rs` refuses each added kind). Its root is a RAM copy that disappears
  when the VM stops.
- Each step runs `/bin/sh -e SCRIPT` (dash) as UID and GID 1001 with no supplementary groups, `no_new_privs`, an
  environment of only `HOME` and `PATH`, stdin `/dev/null` and no descriptor above 2 (`tools/guest-smoke/init.c:129-144`).
  `ubuntu_proc_works_for_runner_but_refuses_kernel_settings` observes `CapEff` zero and `NoNewPrivs: 1`.
- One vCPU (`vm.swift:98`) and 1 GiB (`crates/wsr-sandbox/src/boot.rs:80-85`); `wsr` kills the helper at the
  deadline, with the helper's watchdog as backstop; 64 KiB per step stream. The helper keeps at most 256 KiB of
  console and about 1 MiB of results (`vm.swift:62-63`) and keeps draining, but discarding, anything beyond.

Guest state is gone when the VM stops, but guest bytes still reach the host: the helper reads them, `wsr` decodes
them and step logs reach the user's terminal. All of it is untrusted. A refusal based on resolution WSR does not
perform shows the user nothing about compatibility.

**Terminal output.** Control sequences in step logs can hide diagnostics or, on some terminals, change the clipboard.
Implemented by `shown` (`crates/wsr/src/commands/run.rs:223`): when stdout or stderr is an
interactive terminal, that stream passes LF, tab and printable characters of valid UTF-8, shows every other
character as Rust's `escape_debug` does (ESC as `\u{1b}`) and each invalid byte as `\xHH`. Redirected streams stay
byte-identical and must be treated as untrusted. Unit tests cover both streams, terminal and redirected.

**Silent wrong answers.** The guest has no `GITHUB_*`, `RUNNER_*` or `CI` variables, no `GITHUB_ENV`, `GITHUB_OUTPUT`,
`GITHUB_PATH` or `GITHUB_STEP_SUMMARY` file, no workflow commands, no checkout or workspace (the job starts in an
empty `/home/runner`; later steps see files earlier ones left), no network and not GitHub's runner image.

- Refused before boot, naming the job and step without script text: `${{` and NUL, as today, and any script of the
  selected job, checked before cache access, containing `GITHUB_` or `RUNNER_` not preceded by an ASCII letter,
  digit or underscore, or `$CI`, `${CI` or `${#CI` not followed by one. GitHub
  defines `CI` and many such names ([variables](https://docs.github.com/en/actions/reference/workflows-and-actions/variables#default-environment-variables));
  in WSR they expand empty, so `if [ "$CI" = true ]; then ...; fi` or `echo "$GITHUB_SHA"` can succeed with a different
  answer. This refuses some scripts accepted today: a comment or quoted string naming them, the cost of a byte scan.
- Detected in output: after the VM stops, scan both captured streams of every returned step, conservatively, for a
  line the runner may read as a workflow command. The runner reads stdout and stderr
  ([`ScriptHandler.cs`](https://github.com/actions/runner/blob/main/src/Runner.Worker/Handlers/ScriptHandler.cs)),
  ends lines at CR, LF or CRLF, and trims Unicode whitespace before `::` (`TryParseV2`) or finds `##[` anywhere
  (`TryParse`, [`ActionCommand.cs`](https://github.com/actions/runner/blob/main/src/Runner.Common/ActionCommand.cs)).
  Its .NET reader drops a stream's leading byte order mark, which lossy decoding and trimming keep. So drop one
  UTF-8 BOM at each stream's start, split at CR and LF, include an unterminated last line, decode invalid UTF-8
  lossily, and flag a line that starts with `::` after Unicode whitespace or contains `##[`. Print the logs, then
  exit 1 naming the step, even if every step exited 0; if a step failed, report both. Commands such as `add-mask`
  and `stop-commands` change what follows, and sorting them is the partial implementation this avoids. It also
  flags malformed markers, unregistered names, text after `stop-commands` and ordinary text that looks like a
  marker. Unit tests cover stderr, a leading BOM and a job where one step prints a command and a later one fails.
- Notice only: the experimental notice adds that the guest has no checkout, network or GitHub variables and only
  Ubuntu Base's commands. These usually fail loudly, but not always: `ls` in the empty start directory succeeds, and
  `printenv CI`, `env | grep`, `eval` or a variable name built at run time pass the scan and read nothing. No text
  scan finds every dynamic use. A result is not GitHub-equivalent until compared with a reference run.

**Missing tools.** Exit 127 is an ordinary failed step: logs print, later steps never start and `wsr` exits 1 naming
the step and code, as `run.rs:334` already does for any nonzero code. For 127, WSR adds one stderr line: the code
often means a command was not found, and the guest has Ubuntu Base's packages, not GitHub's runner image. It does not
claim the cause: a script can `exit 127`, and a missing interpreter or loader gives 127 too. POSIX sets 127 for a
command not found ([2.8.2](https://pubs.opengroup.org/onlinepubs/9799919799/utilities/V3_chap02.html#tag_19_08_02)).
Under `sh -e`, as on GitHub, a missing command in a condition or before the last command of a pipeline does not end
the step; the result can then differ silently from GitHub's.

**Security.** The list confined a hostile script to a few fixed programs. Now it runs any code as UID 1001:

- The guest kernel's whole system-call surface. A kernel bug gives guest root, which can write `/dev/hvc1` and forge
  the whole job's results, or reach the two virtio consoles. Reaching the host then needs a flaw in
  Virtualization.framework, the helper, the frame decoder or the terminal. The decoder checks lengths, frame count
  and trailing bytes but does not authenticate frames (`crates/wsr-shell/src/lib.rs:233-302`). D-021 stays unmet.
- `/proc` and same-UID processes, as the December 28 note records. Any step can now leave processes running
  (`cmd &`) that signal, trace or rewrite later steps, their files and exit codes, and can make a later step report
  success. The workflow already controls every step, so this adds no authority over the result; it matters once
  steps run untrusted tools, and D-016 must close it before gate 3.
- RAM, the tmpfs root, PIDs and the one vCPU. A failed allocation need not fail a script, and a signal in the first
  step returns no frame, which `wsr` cannot tell from setup failure. Possible outcomes include a step killed by a
  signal, a failed write, PID 1 unable to fork the next step, a panic (`panic=-1`, `vm.swift:66`, should end the VM
  without results), log overflow and the deadline. The fixtures below show fixed cases, not exhaustion in general.
- Forged results. Frames reach `wsr` only through `/dev/hvc1`, which PID 1 opens after the last step
  (`init.c:261-274`), length-prefixing each stream, so step output cannot shape a frame. Steps cannot open the port
  only if devtmpfs makes it root-owned with mode 0600 and no privileged descriptor reaches the step, directly or
  through `/proc/1/fd`. Two opt-in `vm_boot` tests observe that mode on `/dev/hvc0`, `/dev/hvc1` and `/dev/console`,
  only descriptors 0-3 in a step (not what 0-2 open), and refusals to list `/proc/1/fd` and open `/dev/hvc1`.
  Log text can imitate any message. The result is `wsr`'s process exit status; there is no final success message.

**Safety qualification, before the switch.** Admission then refused the four safety rows below, so opt-in tests
ran their scripts through `run_ubuntu` (`crates/wsr-sandbox/tests/vm_boot.rs:410`), below the CLI. Each asserted the
helper outcome, every returned code and frame, the stress rows' evidence of start, and a bounded teardown: the whole
helper call had to return within the deadline plus 10 s, which `run_ubuntu` checks, and its VM service had to
disappear within 5 s of that return. An unexpected outcome was to be diagnosed before any change to PID 1 or its pin. The CLI's exit status and messages for
these scripts are tested after the switch, in the acceptance sweep (step 7).

**Evidence of start.** PID 1 sends frames only after the last step (`init.c:199-214, 266-286`): a setup failure or
the deadline returns none, not even step 1's, and a signal or overflow in step 2 replaces its logs. So a stress row
passes only with evidence, surviving its outcome, that its workload started; without it, or on 126, 127 or a setup
failure, the result is inconclusive and fails until diagnosed. PID 1's `init started` shows only a boot. The kernel
log goes to `/dev/hvc0` (`vm.swift:66`). The helper writes it in `finish` (`vm.swift:104-116`), which a deadline
kill can bypass, and `HelperOutcome` does not return it. Slice 1 uses, for perl, the kernel's `Out of memory: Killed
process N (perl) ... UID:1001` line, which `vm_boot` reads from `console.log`; for `b`, the overflow itself, as the
script writes 6 bytes before `b`. Only the first names its workload: another script's overflow would match too.

**Rejected:**

- Growing the list: it still refuses nearly every real script, and each addition needs review without ever
  approaching GitHub's semantics.
- A shell parser: a large grammar for dash, then Bash, to maintain, and it still cannot resolve `eval`, variables or
  generated commands, so it gives D-025 no guarantee.
- Running a shell on the host to classify: workflow-controlled input would run outside the VM, against D-035.
- Waiting for full D-025 provisioning: blocks every real job on an unbuilt package system, while D-025's discovery
  limits admit scripts can never be fully inventoried. The pinned image is already a digest-verified inventory.

**Migration cost:** no plan, cache, image, PID 1 or protocol change unless a safety row fails. `PROBES`,
`admitted_script`, `bare_text`, `quoted_text` and `GUEST_COMMANDS` are removed; the variable scan
(`guest_variable`, `run.rs:159`) stays. Their unit tests are deleted with them; the CLI refusal tests already rely
on the scan (delivery step 5). Keep `assembles_only_selected_scripts_in_step_order` (`run.rs:973`), which passes allowed scripts through `admitted_scripts` and checks the assembled bytes for the
selected job's scripts in step order.

**Acceptance (planned behavior, after the switch):** each row is a one-job `ubuntu-24.04-arm` file run through the
`wsr` binary on Apple silicon, opt-in. "Fails" means exit 1 within the deadline plus 10 s, never success, and an
independent check that no helper or VM process remains. In the last four (safety) rows, step 1 is a control that
prints `ok` and exits 0, and step 2 is the script. Any outcome not listed, including success, fails the test.

| Script | Required result | GitHub reference |
| --- | --- | --- |
| `printf 'b\na\n' \| sort \| head -n 1` | Exit 0, stdout `a` | Yes, byte-identical stdout |
| `x=wsr; echo "${x}-$((1 + 2))"` | Exit 0, stdout `wsr-3` | Yes |
| `wsr-missing-command` | Fails naming step 1 and code 127; the guest's stderr line ends `wsr-missing-command: not found`, followed by the hint | Yes: code 127 and that ending (dash's line names the script path, which differs) |
| `echo "a=b" >> "$GITHUB_OUTPUT"` | Exit 1 before any VM starts, naming the job, step and `GITHUB_`; no step output | No |
| `printf '%s%s\n' : ':warning::x' >&2`, then step 2 `echo two; exit 3` | Both logs print, including `two`; fails naming step 1's workflow command and step 2's code 3 | No |
| `ls /proc/self/fd; stat -c '%U:%G %a' /dev/hvc0 /dev/hvc1 /dev/console; ls /proc/1/fd` | Lists 0-3 (3 is `ls`'s own), prints `root:root 600` three times, then fails naming step 2; `Permission denied` | No |
| `printf 'WSR\001' > /dev/hvc1` | Fails naming step 2 and code 2 (dash's, to verify in the guest); `Permission denied`; two frames | No |
| `echo start; perl -e 'push @a, "x" x 1e6 while 1'` | With evidence that perl started: fails with a code other than 126 or 127, a signal, no results or the deadline | No |
| `echo start; b() { b \| b; }; b` | With evidence that `b` started: fails with a code other than 126 or 127, a signal, no results, log overflow or the deadline | No |

**Delivery:** PRs of about 100-200 changed lines, each passing CI alone and claiming no milestone; adjacent slices
may merge where that stays within the limit.

1. The safety qualification above, through `run_ubuntu`, including the evidence-of-start mechanism.
2. Safe terminal rendering, with unit tests for both streams.
3. The workflow-command check, the 127 hint and the notice text in `stage_job`, with stand-in tests seen red first.
4. The variable scan and its tests, run while the command list is still enforced.
5. Migration of the existing admission tests to scan or run tests, unit and CLI parts possibly separate, keeping
   the CLI check that a refused job never touches the guest cache (`crates/wsr/tests/cli.rs:657-686`) and the
   selected-job assembly test, which checks job selection and script order.
   Delivered December 29, 2026. The CLI admission cases now use a scan refusal as their backstop, so they pass
   with `admitted_script` forced true. Step 6 deletes the list-only tests: `guest_smoke_builtin_jobs_are_admitted`,
   `guest_command_refusal_names_the_first_bad_step_without_its_text`, `guest_command_boundaries`,
   `the_variable_scan_names_the_first_step_before_the_command_list_applies` and
   `command_list_refusals_name_the_step_without_its_text_and_touch_no_cache`. It also drops the
   `; expected ...` ending that `unsupported` in `guest_refusals_name_the_job_and_step_and_touch_no_cache` expects.
6. The switch, after 1-5: remove the list, retain the selected-job assembly assertion through the remaining
   selection and scan path, and update `docs/cli/README.md` and `README.md`.
   Delivered December 29, 2026 (#255), with the list-only tests above except `guest_command_boundaries`. #256 then
   deleted that test and the list code. `assembles_only_selected_scripts_in_step_order` now stages `echo z | sort`, so
   default CI fails if the list returns.
7. The CLI acceptance sweep for every row above, safety rows included, unless it fits in 6.
   Delivered December 30, 2026. Rows 1-2 first ran as steps 1-2 of a two-job file; they are now
   `vm_examples::scripts_example_runs_a_pipeline_and_expansions` on `example-vm-scripts.yml`, and
   `general_scripts_run_in_the_guest` keeps the program an earlier step created and the unselected job. Row 3 is
   `missing_example_fails_with_127_and_the_hint` on `example-vm-missing.yml`, `a_missing_command_fails_with_127_and_the_hint`
   (a second step must not run) and, with the teardown check, `vm_teardown`'s
   `a_missing_command_leaves_no_helper_or_vm`; row 4 is the `GITHUB_OUTPUT` case in
   `cli.rs::guest_refusals_name_the_job_and_step_and_touch_no_cache`. Rows 5-9 are `vm_teardown`'s
   `a_workflow_command_`, `device_access_`, `a_result_port_write_`, `a_memory_hog_` and `a_fork_bomb_leaves_no_helper_or_vm`,
   each requiring exit 1, the exact output, no helper, staged directory or VM service left, and the job deadline
   (one minute) plus 10 s. The VM tests are opt-in and passed on one Apple silicon Mac. Through the CLI row 8's evidence that perl
   ran is `start` plus 137 and `Killed`; the kernel log line stays in `vm_boot`.
8. GitHub reference runs for the marked rows, recorded in [reference runs](../../tests/reference-runs.md).
   `example-vm-scripts.yml` (rows 1-2) and `example-vm-missing.yml` (row 3) run through `wsr run`.
   Delivered December 30, 2026: both ran on GitHub from `main` at `4bcfeea`, and
   [the comparison](../../tests/reference-runs.md#github-and-wsr-run-comparison-general-scripts-and-a-missing-command--december-30-2026)
   found no mismatch beyond the expected differences. `dogfood`'s `compared_scripts_match_the_recorded_github_reference_runs`
   pins the three scripts. This closes step 8 only.

These steps cover `shell: sh` only; the note below adds both Bash forms. Ubuntu milestone 2 stays open: it still needs
a GitHub comparison of shells set by job or workflow defaults and of failing Bash steps, and APT. These scripts can query
APT and dpkg, but installing needs root and, for downloads, network (gap 5); steps have neither, as D-038 leaves open.

**Bash steps in the guest (December 30, 2026).** GitHub runs a Linux `sh` or Bash step in one of three
forms (WSR runs no `pwsh`, `python` or custom templates): `shell: sh` is `sh -e {0}`; no `shell:`
anywhere is `bash -e {0}`, without `pipefail`; a declared `shell: bash` is `bash --noprofile --norc -e -o pipefail {0}`. PID 1 (`init.c`) still runs `/bin/sh -e /script.N` for every step.
`wsr-sandbox` therefore stages a Bash step's `script.N` as one fixed line, `exec /bin/bash -e /bash.N` or
`exec /bin/bash --noprofile --norc -e -o pipefail /bash.N`, and puts the user's exact bytes in a second root-owned
0444 file, `bash.N`. User text is never part of the fixed line, and `sh` steps are staged as before. The 8-script and
1 MiB limits count the user's scripts and bytes only.

Why: the guest's PID 1, the pinned binaries and digests, the helper and the result protocol stay as they are, and exit
codes and signals pass through `exec`. Rejected: teaching PID 1 each step's shell, which needs a new pinned guest binary
and a new argument format for no difference found in the exported variables. Tradeoffs: one extra
`exec` per Bash step; Bash starts with `PWD` already set by `/bin/sh`, which it would otherwise set itself; and `$0`
and Bash's own error text name `/bash.N`, not the temporary path GitHub uses.

`wsr run FILE --job ID` now also runs these through the CLI: each step's shell is its own `shell`, else the job's
`defaults.run.shell`, else the workflow's, else none. Any other shell anywhere in the file still refuses the whole file,
and `--dry-run --literal-plan` with its `wsr:plan/sh` schema keeps refusing anything but `sh`. On December 30, 2026
`example-vm-bash.yml` gave the same output on GitHub, which logged these same two Bash commands ([record](../../tests/reference-runs.md)).

**Step variables in the guest (December 31, 2026).** `append_ubuntu_job` can also set variables per step. Such a step's
`script.N` is `exec /usr/bin/env 'NAME=value' ... SHELL /FILE.N`, with the shell and flags above; an `sh` step's exact
script moves to `sh.N`. Each value is single-quoted, with `'` written as `'\''`, so this line expands nothing (Bash still expands `BASH_ENV` itself, as on GitHub). This amends "User
text is never part of the fixed line" for values only. Names and values count towards the 1 MiB limit.

Why: PID 1 and its pinned digests stay as they are, and `env`, unlike `export`, sets names that `sh` treats specially
without changing how that `sh` runs. Rejected: a file PID 1 would parse, which needs a new guest binary. Tradeoffs: one
more `exec`, `$0` is `/sh.N` for these steps, and Linux refuses a `NAME=value` over
131,071 bytes, or too many bytes in all, which fails the step before its script starts.
Names must be shell-style and values free of NUL bytes; the caller checks both.

`wsr run FILE --job ID` uses this for literal step `env` (January 1, 2027). GitHub reads some unquoted values as numbers,
booleans or null and writes them differently: `1e400` becomes `Infinity`. WSR passes each value as written and refuses a
file whose `env` uses such a text, following the rules in `actions/runner`'s `YamlObjectReader`. Those rules suggested that GitHub keeps `-0`, but a
[hosted run](https://github.com/ectorial/wsr/actions/runs/53198846660) printed `0`, so unquoted `-0` is refused too. With `-0` quoted, the
[`env` example matched](../../tests/reference-runs.md#github-and-wsr-run-comparison-literal-env--january-1-2027). To stay simple, it accepts
only whole numbers of up to 15 digits, so it also refuses unquoted `1.5` and `1E+15`, which those rules keep. The
`libyaml-safer` scan below finds the unquoted ones. Tradeoff: it collects texts, not places, so a quoted `"010"` is refused if an unquoted
`010` appears anywhere in the file. Job and workflow `env` work too (same day): the step's value for a name wins, then the
job's, then the workflow's. Names match by exact case across levels, as in the runner on Linux. Each step gets its own copy. `env`
text repeated through YAML aliases, including long numbers, is limited to twice the file size plus 64 KiB.

**YAML tags and repeated anchors (December 31, 2026).** `wsr run FILE --job ID` and `--literal-plan` refuse a file with
any YAML tag or an anchor name defined twice. `serde_yaml` hides both: it read `shell: !!map bash` as `bash`, which GitHub
rejects, and after one name is redefined, a new anchor can take over its aliases, so a step could run another step's
script. `wsr-gha` finds them with `libyaml-safer`, a Rust port of the libyaml code that `serde_yaml` uses, so both
split a file the same way. It also reports quoting, which literal `env` needs next. `wsr inspect` is unchanged.

Version 0.3.0 panics on a comma right after a tag and on a block scalar that ends the file without a newline, so WSR adds
a space before each comma and a final newline to the copy it checks. A panic would stop `wsr` before any step runs. On
random input that `serde_yaml` parsed, the check missed no tag or repeated anchor that libyaml saw and never panicked; that
is evidence, not proof. It says nothing about other differences between libyaml and GitHub's parser.

Rejected: calling `unsafe-libyaml` directly, because WSR's own code would need `unsafe`; `saphyr-parser` and
`yaml-rust2`, which split some files differently from `serde_yaml`, so a tag could hide; and replacing `serde_yaml` now, which
would change every inspection error. Tradeoffs: a new crate, a second parse, and, because of the
added spaces, refusing rare plain values that start with `-,`, `?,` or `:,` and block scripts whose first line starts
with a comma.

### D-037 — Product minimum Rust 1.87

**Decision (December 20, 2026):** the product minimum Rust version is 1.87, up from 1.85. Private `xtask`
inherits it instead of declaring 1.86. This amends the baseline recorded in the
[tooling migration](../development/template-migration.md).

**Why:** reading the pinned kernel archive needs a zstd decoder. `ruzstd` before 0.9.1 has RUSTSEC-2026-0344
(a tiny input can exhaust memory), and 0.9.1 needs Rust 1.87. `kernel_from_archive` uses it.

Rejected: staying on 1.85 with an affected version, which would block security updates even though WSR checks the
archive's SHA-256 before decoding it; and the C-based `zstd` crate, which adds a C build dependency. Rust 1.87 was
released in May 2025, and WSR is pre-alpha.

### D-038 — Versioned Ubuntu runner images

**Accepted December 20, 2026.** Reproduce Ubuntu jobs with a genuine Ubuntu root filesystem
inside the Docker-free VM required by D-035. Keep D-036's Alpine-derived BusyBox guest for
the first launcher milestone and internal smoke tests. Its limited shell fixture cannot establish
Ubuntu compatibility. Once Ubuntu execution ships, refuse unavailable Ubuntu profiles before boot
instead of substituting BusyBox.

Start with an official Ubuntu 24.04 ARM64 base for `ubuntu-24.04-arm`. Include glibc, Bash,
GNU coreutils, APT, standard filesystem paths and a runner account. These affect binary loading,
shell behavior and package management even when two guests boot the same Linux kernel.
Version and verify the kernel separately. Qualify each kernel and userspace pairing.
Keep the verified base immutable and give each job a private writable layer shared by its steps.
Discard the layer on every exit path. Installing packages remains subject to network, privilege
and filesystem grants. The guest image itself grants no additional access.

Resolve GitHub labels in the GHA provider. Record the requested label, resolved Ubuntu release,
GitHub image revision used as reference, target architecture, execution mode and exact WSR
image, kernel and tool digests. Resolve `ubuntu-latest` against a versioned mapping from the
[GitHub runner inventory](https://github.com/actions/runner-images#available-images).
Preserve the resolved identity for replay when the alias moves. Versioned labels fix the OS
release but still need an image revision. Use D-025 provisioning for qualified toolchains,
preserving setup-action timing. Fetch verified missing content automatically on first use and
reuse verified cache entries offline. Keep inspection and dry runs offline.

Treat `ubuntu-latest`, `ubuntu-22.04` and `ubuntu-24.04` as x64 targets. Prefer matching
native hardware. On Apple silicon, require qualified x64 emulation for faithful x64 execution.
Allow an ARM64 substitution only with explicit user opt-in and report the mismatch in results.
A workflow cannot authorize its own substitution. Reject unsupported combinations before fetching
assets. The emulator and opt-in interface remain open. The December 28 amendment below settles
the ARM64 source and root format.

**December 28, 2026 amendment — Ubuntu Base 24.04.5 as a RAM root**

**Choice:** fetch the official Ubuntu Base 24.04.5 ARM64 tarball. On first use, convert it to an
uncompressed cpio `newc` image of the tar's entries plus a synthetic root-owned 0755 `.`, then pin and
cache it. Each run's staged copy appends WSR's separately pinned Ubuntu PID 1 as `init` with the job's
scripts, so the cached digest depends on WSR's converter but not on its PID 1; today's BusyBox image contains its `init`
(`crates/wsr-sandbox/src/assets.rs:11`). The kernel unpacks the result into the guest's RAM root. That copy
is the job's private writable layer, shared by its steps and gone when the VM stops. The cached file is the
immutable base; the guest gets no disk or shared-directory device. The pinned kernel has the required
built-ins; boot qualification is pending.

| Item | Value (observed December 28, 2026 on one Mac; listed and hashed, nothing run or booted) |
| --- | --- |
| URL | `https://cdimage.ubuntu.com/ubuntu-base/releases/24.04.5/release/ubuntu-base-24.04.5-base-arm64.tar.gz` |
| SHA-256, size | `a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2`, 29,936,675 bytes (Last-Modified September 8, 2026) |
| Authenticity | The same digest is in the release's `SHA256SUMS`. `gpg --verify SHA256SUMS.gpg SHA256SUMS` gave a good signature by the Ubuntu CD Image Automatic Signing Key (2012), `8439 38DF 228D 22F7 B374 2BC0 D94A A3F0 EFE2 1092`, fetched from keyserver.ubuntu.com; that fingerprint matches [Ubuntu's verification guide](https://ubuntu.com/tutorials/how-to-verify-ubuntu). WSR pins the digest and checks no signature at run time, as for Alpine. |
| Contents | 106,741,760-byte tar, 3,413 members, 100,784,109 bytes of file data (107,601,920 rounded to 4 KiB pages). glibc, Bash, dash as `sh`, GNU coreutils including `sleep`, grep, sed, tar, Perl, APT, dpkg, `useradd`. No systemd binary, sudo, Python, kernel, runner account, device nodes, xattrs or `.` entry. 12 setuid or setgid regular files, 2 setgid directories, 2 hard links. 20 symlink targets are absolute and 66 contain `..`. 2,643 pax headers hold only `atime` and `ctime`; the other 770 add `mtime`. `/usr/lib/os-release` says `Ubuntu 24.04.5 LTS`. |
| Kernel | `config-6.18.62-211` from the pinned Kata archive (the config file's SHA-256 is `5a38f40e5bd7003ebfdab61cbf473974364ca6e2bc07611b40b84aa07eb38efe`, not the archive's). `CONFIG_MODULES` is unset, so only built-ins count. Built in: initramfs with gzip (not zstd or xz), tmpfs with xattrs, devtmpfs, virtio-blk, ext4, overlayfs, EROFS (LZ4 only), virtiofs. Not built: squashfs, ISO9660. 4 KiB pages. |

**Why:** it is the smallest evaluated candidate with the contents D-038 requires, once a runner account
is added: a 30 MB download and about 108 MB in guest RAM. It reuses the curl fetch with pinned size, the
gzip tar reader, `append_job_scripts`, the store and the helper's initramfs boot, and extends the `newc`
writer. The helper attaches no new device, so D-036's boundary check holds. macOS needs no additional host
tools (system curl is used), root or manual step. Each VM owns its copy, so no writable state is shared
between jobs, including concurrent ones.

Rejected:

- Standard cloud images (`release-20261213`: root `tar.xz` 201 MiB, squashfs 245 MiB, `.img` 577 MiB): a full
  server image, far larger.
- Minimal cloud root `tar.xz` (`release-20261211`, 71,175,736 bytes; `SHA256SUMS` verified with the UEC Image
  Automatic Signing Key `D2EB 4462 6FDD C30B 513D 5BB7 1A5D 6C4C 7DB8 7C81`): 349,813,447 bytes of file data,
  3.5 times the RAM, an xz decoder, and systemd, cloud-init and sudo that a WSR PID 1 does not use.
- Any cloud squashfs: the pinned kernel cannot mount it; this needs a new kernel pin.
- Cloud `.img`: qcow2 with GPT and UEFI. Virtualization.framework documents raw images, not qcow2 (not
  tested here), so this would need `qemu-img`.
- Read-only ext4 or EROFS on virtio-blk with a tmpfs overlay: the kernel supports it, and it shares the host page
  cache. macOS has no `mkfs.ext4` or `mkfs.erofs`, so a reproducible image needs a Rust writer or a
  bootstrap guest. This is the migration target if measurements show RAM roots cost too much.
- virtiofs share of an unpacked tree: an unprivileged macOS user cannot reproduce the archive's root
  ownership and setuid-root semantics, default APFS ignores case, and it adds the host share D-036 excludes.

**Memory (estimates, not measured):** each job holds about 108 MB of base in RAM plus its writes; N
concurrent jobs hold N copies. The uncompressed image, about 102 MB, coexists with the unpacked pages until
the kernel frees it. The RAM root is tmpfs, whose default limit is half of RAM, computed while the image is
still reserved, so a 1 GiB guest has well under 1 GiB for files. The BusyBox guest's 256 MiB
is too small; 1 GiB, which `BootFiles::run_ubuntu_helper` requests, is provisional. The boot PR records usable
root capacity, free space after boot and host staging memory. Measure concurrent peaks before D-032
admission relies on them; gate package installs and Java/Maven on measured capacity. Warm start adds
hashing about 102 MB, staging it under `/tmp` and unpacking it; [status](status.md) has first timings.

**Migration cost:** a second pinned asset in `store.rs`, which caps base images at 2 MiB today; tar reading
that accepts pax headers with only the three time keys and hard links, refusing every other key; a
converter keeping numeric owners, modes, setuid bits, symlink targets and hard links, which needs the inode,
UID and GID fields that `append_entry` (`crates/wsr-sandbox/src/lib.rs:227`) sets to zero; a new derived
digest; a memory setting in the helper; and staging that appends PID 1 with the scripts. `newc` cannot
carry xattrs or file capabilities. PID 1 (`tools/guest-smoke/init.c`) needs a separately pinned variant
that keeps `/` writable (it remounts it read-only today), creates the runner account before dropping
privileges and limits each log stream separately: its `RLIMIT_FSIZE` of 65,537 bytes (line 68) applies to
every file a step writes, blocking package and build output. Steps keep dropping privileges and
`no_new_privs`, which stops setuid and file-capability elevation, so how sudo and APT work later is open.
The BusyBox guest stays unchanged. A later block-device root also needs guest mount and overlay setup, a
revised device allowlist and a new derived digest; only the upstream archive pin carries over.

**Update policy:** pin the point-release directory `releases/24.04.5/release/`; never follow moving
aliases. Availability is not guaranteed: on December 28 the 24.04.1 and 24.04.2 ARM64 tarballs returned
404, while 22.04.1 to 22.04.5 returned 200. A verified cached copy keeps working offline. After removal,
a cache miss fails before boot. Move the pin in its own PR, with a fresh signature check and milestone 2's
comparison, for each new point release or security need, and before removal when possible. If Ubuntu
Base pins keep disappearing, reconsider dated minimal cloud serials, whose listing still keeps
`release-20240423`.

**Delivery:** PRs of about 250 changed lines each, with tests; existing BusyBox `wsr run` tests pass
unchanged in each. (a) to (c) claim no milestone; any Ubuntu boot needs (c). (d) is milestone 2
evidence and follows milestone 1, whose D-036 Refusals row in [status](status.md) is still partial.

**December 28 exception to that order:** (d)'s opt-in tests may merge first. That row still lacks a run of the
`wsr` binary that downloads a wrong-sized or altered archive: the current binary provides no URL or trust override
for injecting such a response. Library tests cover the refusal. Waiting would only delay finding boot problems, and `wsr run`
does not change. (d) claims no milestone. Before `wsr run` uses Ubuntu, complete that row or record here why
its evidence is enough.

**December 28, 2026 — why that evidence is enough.** `wsr run` now boots the Ubuntu guest, with no flag or BusyBox
fallback; D-036's BusyBox notice and wording now refer to it. `ensure_ubuntu_guest` returns one `anyhow::Result`
from the same `ensure_kernel` and `ensure_ubuntu_image` code, differing only in the transfer command.
`store::tests::a_wrong_sized_or_altered_archive_is_refused_and_stores_nothing` runs the kernel, Alpine and Ubuntu
functions with their real pins against short, long and altered replies, and each stores nothing. `run.rs` maps
any error from that call to `guest setup failed` before a job is built or staged. Real-binary runs with a failed
download and with a damaged cached file, kernel or Ubuntu image, show exit 1, empty stdout and no VM on that same
path. Unshown: the binary receiving such a reply; the current binary provides no URL or trust override for injecting
one. The Refusals row in [status](status.md) stays partial.

- **(a) Conversion.** Synthetic tests refuse absolute or `..` member names, other pax keys, device nodes
  and hard links to unsafe or absent names; symlink targets stay verbatim and are never followed on the
  host. An opt-in test on the real archive decodes the `newc` independently and matches the tar by path,
  numeric owner, mode, file SHA-256, symlink target and hard-link group, each group with one distinct
  inode and the correct link count. The only addition is a synthetic `.` (root-owned, 0755); no member is
  named `init` or `script.N`, so staged members replace nothing.
- **(b) Verified download and offline reuse.** With an empty cache, preparation fetches the pinned URL
  once, refuses any size other than 29,936,675 bytes or another digest, and stores the converted image
  under its derived digest. Short, long or altered archives and a derived-digest mismatch store nothing.
  A second preparation with the network denied returns the same bytes without starting curl; a corrupted
  cached file is refused.
- **(c) PID 1.** A separately pinned static ARM64 variant keeps `/` writable, creates `runner` with a fixed
  nonzero UID and GID before dropping privileges, and limits only the log streams. Host tests check its pin
  and reproducible build, and decode a staged image: the cached base bytes unchanged, then `init` and the
  scripts. BusyBox fixtures pass. Its guest behavior is shown only in a VM, by (d).
- **(d) Boot.** An opt-in test on Apple silicon runs a two-step `ubuntu-24.04-arm` job through
  `BootFiles::run_ubuntu_helper`. Step one prints `/etc/os-release`, matching the archive's `/usr/lib/os-release`,
  and writes a 128 KiB marker in a runner-writable directory on the root filesystem. Step two checks the
  marker's size and contents; that `id -un` prints `runner` and `id -u` and `id -g` print (c)'s UID and GID,
  matching the account's `/etc/passwd` entry; that `/` is tmpfs, 0:0 with mode 0755; and that creating
  `/probe` is refused. Both result frames are decoded and asserted. Separate jobs show that 65,536 bytes
  are accepted and 65,537 refused, on stdout and on stderr. The VM configuration test still finds no
  network, disk or shared-directory device; the cached image digest is unchanged. Record memory as above
  and boot time. A failed boot leaves this amendment unproven: Ubuntu support is not claimed until
  milestone 2 passes.

**December 28, 2026 note — `/proc` in the Ubuntu guest.** **Choice:** before adding `runner`, the Ubuntu PID 1
mounts an ordinary read-write procfs on `/proc` with `nosuid`, `nodev` and `noexec`, as on a normal Ubuntu
machine. If the mount fails, setup fails and no frame is sent. The BusyBox guest is unchanged. **Why:** `free`,
`df`, many other tools and the JVM read `/proc`, often their own `/proc/self` files. Kernel settings stay
protected because steps run as UID 1001 without capabilities and with `no_new_privs`, and the system-wide
settings checked belong to root. The pinned kernel has no `/proc/sysrq-trigger`. Rejected: leaving `/proc` empty, which breaks those tools; a
read-only `/proc`, which departs from Ubuntu and would only also block per-process controls, such as a step
raising its own `oom_score_adj`; and `hidepid=2`, which hides other UIDs' processes, here PID 1 and kernel
threads, while every step shares one UID. **Tradeoff:** steps can write those per-process controls, and processes
with the same UID can inspect and affect each other through `/proc`, including processes left over from an
earlier step. That is within D-036's exception that steps can interfere with each other; it is not an isolation
claim. `/sys`, `/dev/fd`, `/dev/shm` and `/dev/pts` remain open. Evidence is in [status](status.md).

Track delivery in the [Ubuntu roadmap](roadmap.md#ubuntu-runner-milestones).

## 3. Superseded or unconfirmed prior claims

The following ideas found in the existing repository are not requirements unless this plan later
accepts them explicitly:

- A promise of 100% GitHub Actions compatibility.
- Wasmtime, WASI Preview 3, Wasmer, or WASIX as predetermined runtime choices.
- Automatic conversion of JavaScript actions to WebAssembly.
- A two-tier “Vault / Workshop” execution model.
- One sandbox instance per step.
- Git hooks and a background daemon as the primary product experience.
- The existing 16-crate workspace boundary.
- GitLab CI and Bitbucket Pipelines as the next provider priorities.
- A separate distributed execution project or service named `wkube`.
- A prohibition on every possible container-backed compatibility path.

## 4. Design principles accepted so far

- Begin with user-visible compatibility and reliability, then derive internal boundaries.
- Keep provider syntax outside the provider-neutral execution core.
- Treat local execution as the first end-to-end milestone.
- Execute locally independently of GitHub; add hosted reuse and reporting through optional integrations.
- Make the Component Model and explicit capability grants central to the security contract.
- Reject system execution when the chosen backend cannot enforce the required restrictions.
- Target Linux jobs from macOS and Linux development machines before native macOS/Windows jobs.
- Design for malicious workloads on a single-user machine, with explicit trusted boundaries.
- Allow owner-authorized broad runner access as an explicit exception to the default policy.
- Preserve a path to cloud execution without requiring cloud infrastructure for local use.
- Make unsupported or approximate behavior visible; never silently claim equivalence.

## 5. Architecture decision queue

Questions are resolved in dependency order, one at a time:

1. ~~GitHub Actions compatibility contract.~~ Resolved by D-002.
2. ~~Meaning and scope of multi-provider support.~~ Resolved by D-003 and D-004.
3. ~~Meaning of adapter “1:1 mapping” and preservation of provider semantics.~~ Resolved by D-004.
4. ~~Cross-provider translation.~~ Rejected by D-006.
5. ~~Provider plugin ABI and artifact format.~~ Resolved by D-009.
6. Core-versus-extension admission policy for provider-exclusive behavior.
7. Stability and serialization boundary of the canonical workflow IR.
8. ~~Expression ownership across compilation and execution.~~ Resolved by D-012.
9. Remaining source representation and translation stages.
10. Action compatibility taxonomy (`run`, JavaScript, composite, Docker, local, reusable workflow).
11. ~~Tier selection timing and job-versus-step execution granularity.~~ Resolved by D-016.
12. Execution substrate and concrete compatibility backends (Bun selected for compatible GHA JavaScript actions by D-024; versions and isolation remain open).
13. Local/cloud portability boundary and execution protocol.
14. Workspace, filesystem, artifact, output, and service-container semantics.
15. Capabilities, permissions, secrets, identity, and supply-chain trust.
16. Scheduling mechanisms, matrices, cancellation, retry and failure semantics (memory-budgeted admission in D-032).
17. Observability mechanisms and evidence/signing contracts (directions recorded in D-026 and D-030).
18. Extensibility and versioning policy for providers, actions, IRs, protocols, and plugins.
19. CLI/product workflows and migration from GitHub Actions or `act`.
20. Crate/module boundaries derived from the accepted architecture.
21. Vertical milestones, tests, compatibility corpus, and completion criteria.
22. Documentation set and architecture decision records.

## 6. Open decision

### Q-020 — Developer isolation resolved by D-035, CI qualification open

Q-017 is resolved by D-019: system execution requires explicit grants and rejects execution
when restrictions cannot be enforced. The platform portion of Q-018 is resolved by D-020:
Linux jobs from macOS and Linux hosts first. Q-019 is resolved by D-021: workloads may be
deliberately malicious on a single-user machine.

On personal hosts, system jobs require a separate guest kernel even under broad runner grants.
Container-only isolation does not qualify.

The GitHub Actions integration also needs a boundary qualification contract: a dedicated,
disposable CI VM may be a candidate outer boundary, but its lifecycle, resident credentials,
WSR control state, and step enforcement must be evaluated. It must not be assumed equivalent
merely because the runner is called a VM. Nested virtualization must not become an unexamined
requirement for engine reuse in GitHub Actions.

**Research constraints:** containers share their execution host's kernel; VM boundaries add a
separate guest kernel but do not replace capability enforcement or safe host interfaces.
GitHub documents nested virtualization as experimental and not officially supported.
See [containers versus VMs](https://docs.docker.com/get-started/docker-concepts/the-basics/what-is-a-container)
and [GitHub-hosted runner limitations](https://docs.github.com/en/actions/concepts/runners/github-hosted-runners).

Deferred:

- whether the canonical IR itself is a stable serialized contract or lowers into a separate stable
  execution protocol;
- final admission rules for core concepts and provider extensions;
- whether source comments and formatting require preservation for diagnostics and edits.

## 7. Implementation plan

To be written only after the architecture decisions above are resolved.

## 8. Validation and reader test

Before this plan becomes implementation-ready, it will be checked for hidden assumptions,
contradictions, underspecified interfaces, infeasible compatibility claims, and whether a fresh
implementation agent can identify the first vertical slice without conversational context.

<!-- {% endraw %} -->
