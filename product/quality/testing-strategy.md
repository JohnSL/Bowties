# Testing Strategy

## Purpose

This document defines how Bowties uses tests to protect current behavior and reduce regressions.

The goal is not even distribution of tests by file count. The goal is to protect user-visible behavior and high-risk ownership seams with the narrowest effective test.

## Core Rules

- Add or update the narrowest test that can prove the intended contract.
- Keep tests aligned with ownership boundaries: stores for deterministic state, orchestrators for sequencing, components for rendering and emitted intent, routes for cross-component workflow behavior, backend tests for application workflow and persistence, and `lcc-rs` tests for protocol correctness.
- When fixing a regression, encode the failure as a test before or alongside the implementation.
- When intentional behavior changes land, update both tests and the relevant `product/` documents.
- Run Bowties project tooling only from within the Bowties repository. Other workspace repositories are read/search-only compatibility references and must never be built, tested, run, generated, formatted, linted, debugged, package-managed, or mutated.

## Selecting Validation From Changed Files

Select validation from the baseline-relative files changed by the current task, excluding unrelated pre-existing user changes.

Application validation is required when the task changes any of these:

- production or test source
- build scripts or toolchain configuration
- dependency manifests or lockfiles
- generated assets consumed by the shipped application
- profiles, schemas, or configuration consumed at runtime

Choose the narrowest applicable tests, builds, type checks, or artifact validators for those files.

Frontend type check: when the task changes any file under `app/src/**`, run `npm run check` (svelte-check) from `app/` in addition to the tests. It must report 0 errors. Any error is a failure to fix in the same task, not a baseline to compare against. Vitest does not type-check, so a stale fixture or a type drift passes the tests and shows up only here.

A text-based extension such as Markdown, YAML, JSON, XML, or HTML does not by itself make a file documentation-only.

Do not run application tests, builds, type checks, coverage, or runtime diagnostics when the task changes only documentation, planning, or code-navigation content under `docs/**`, `specs/**`, `product/**`, or `aiwiki/**`. Run an artifact-specific check only when one exists and applies, such as a link, schema, customization, or rendering check.

When application tests are not applicable, report:

`Tests not run: changed files contain no source, test, dependency, build, generated runtime asset, or runtime configuration changes.`

## Complete Test Runner

From the Bowties repository root, use PowerShell 7:

```powershell
pwsh -NoProfile -File .\app\run-all-tests.ps1
```

This runs Vitest, bowties-core, Tauri backend, and lcc-rs, then reports per-suite
test counts and status. Paths and working directories are script-relative;
Cargo runs with `--locked`. Each suite runs even if an earlier suite fails.

The script exits `1` when tests fail, a runner returns a nonzero exit code,
command invocation fails, or no recognized completion summary appears.
Execution failures remain separate from failed-test counts, so a compilation or
loader failure cannot appear as a successful `0 passed / 0 failed` suite.
Recognized zero-test summaries are valid.

For changes to this orchestration contract, first run its dependency-free
regression harness, then the real complete runner:

```powershell
pwsh -NoProfile -File .\app\run-all-tests.Tests.ps1
pwsh -NoProfile -File .\app\run-all-tests.ps1
```

## Test Layers

### Store Tests

Use store tests for:

- deterministic state transitions
- derived state rules
- modified/dirty-state logic
- restoring saved state

Current examples include:

- `app/src/lib/stores/offlineChanges.store.test.ts`
- `app/src/lib/stores/layoutOpenLifecycle.test.ts`
- `app/src/lib/stores/syncPanel.store.test.ts`
- `app/src/lib/stores/nodeTree.store.test.ts`

### Orchestrator Tests

Use orchestrator tests for:

- multi-step async workflows
- lifecycle sequencing
- cross-store coordination
- backend call ordering
- workflow guard conditions and branching logic

Current examples include:

- `app/src/lib/orchestration/discoveryOrchestrator.test.ts`
- `app/src/lib/orchestration/configReadOrchestrator.test.ts`
- `app/src/lib/orchestration/offlineLayoutOrchestrator.test.ts`
- `app/src/lib/orchestration/syncApplyOrchestrator.test.ts`
- `app/src/lib/orchestration/syncSessionOrchestrator.test.ts`
- `app/src/lib/orchestration/unsavedChangesGuard.test.ts`

### Component Tests

Use component tests for:

- rendering contracts
- displayed fallback rules
- emitted user intent
- view-only gating behavior

Current examples include:

- `app/src/lib/components/ConfigSidebar/ConfigSidebar.test.ts`
- `app/src/lib/components/ElementCardDeck/SaveControls.test.ts`
- `app/src/lib/components/Sync/SyncPanel.lifecycle.test.ts`
- `app/src/lib/components/NodeList.test.ts`

### Route-Level Tests

Use route-level tests only when behavior crosses multiple lower-level seams and cannot be proven at a narrower owner.

Examples include:

- dialog and layout interactions
- connect, discover, and read flows spanning multiple stores and orchestrators
- user-visible workflow behavior in `app/src/routes/+page.svelte`

Current example:

- `app/src/routes/page.route.test.ts`

### Backend Tests

Use Rust backend tests for:

- application workflow and persistence rules
- command behavior and error classification
- snapshot, layout, and sync helpers
- backend state coordination

When the rule is backend-specific, prefer a Rust test over indirectly proving it only through frontend tests.

#### Windows Harness Activation

`app/src-tauri/build.rs` owns Windows MSVC Common Controls v6 activation.
Library-test executables must start without a manually embedded manifest or an
adjacent manifest sidecar. Tauri retains ownership of binary icons/version
resources; binary/cdylib linker overrides prevent duplicate manifest generation.
Non-MSVC targets retain Tauri's default build behavior.

When changing this build policy, validate both a newly linked test harness and
the application binary. Running the backend suite guards loader startup itself:
a Rust test cannot assert activation after the loader has already failed.

From the Bowties repository root:

```powershell
cargo test --manifest-path app\src-tauri\Cargo.toml --locked
cargo build --manifest-path app\src-tauri\Cargo.toml --locked --bin bowties
cargo check --manifest-path app\src-tauri\Cargo.toml --locked --all-targets
```

Verify artifacts were actually relinked and inspect embedded Common Controls v6
activation and unchanged binary resources. A cached, externally repaired harness
is not evidence that the build policy works.

### `lcc-rs` Tests

Use `lcc-rs` tests for:

- frame, datagram, and protocol parsing or encoding
- alias and discovery semantics
- transport behavior
- reusable protocol helpers used across consumers

Because `lcc-rs` is a reusable protocol library, it should carry stronger low-level test evidence than app glue code.

### Developer Tool Tests

The complete runner does not include `tools/**`. When a change touches `tools/tower-bench`, or the
parts of `bowties-core` or `lcc-rs` it uses (automaton, Tower generator and simulator, layout
files, memory configuration, transport), also run:

```powershell
cargo test --manifest-path tools\tower-bench\Cargo.toml
```

These tests need no hardware. Running the tool against a real Tower is a separate bench step.

## Choosing The Right Test

Use this order when choosing a test seam:

1. Can the contract be proven in a pure helper or store test?
2. If not, can it be proven in an orchestrator test?
3. If not, can it be proven in a component test?
4. Use a route-level test only when the behavior depends on cross-component workflow composition.
5. Use backend or library tests when the owning behavior is not truly frontend behavior.

## Regression-Protection Rules

The current regression pass around offline, sync, discovery, and config workflows reinforces these rules:

- protect lifecycle ownership with owner-level tests where possible
- protect display-name fallback and normalization rules with focused helper, component, or orchestrator tests
- protect sync and offline flows with orchestrator and store tests first
- use route-level tests to guard user-visible behavior that spans multiple layers

High-risk seams that should usually get explicit regression tests include:

- discovery naming and SNIP/PIP enrichment
- CDI gating and download prompts
- connector daughterboard selection persistence, non-modular fallback cleanup, and carrier-fixture drift between the shipped profiles and frontend rendering
- connect-dialog and layout-open interaction
- offline pending-change save, discard, replay, and apply flows
- sync session auto-trigger, dismissal, and reopen behavior
- pending-value restamping after discard, reconnect, and partial apply

## Test Maintenance Rules

- Prefer reusing existing test files that already cover the owning seam.
- Do not duplicate the same contract at multiple layers without a clear reason.
- If a manual bug report still reproduces, add or extend the narrowest test that can fail red first.
- Keep route tests focused on behavior, not implementation detail.
- Keep component tests focused on rendered output and intent emission, not internal orchestration behavior.

## Done Criteria For Behavior Changes

A behavior change is not complete until:

- the owning seam has focused test coverage
- the relevant higher-level workflow still has enough coverage to protect the user-visible contract
- stale tests that encode the old behavior have been updated intentionally
- the relevant `product/` docs reflect the current intended behavior