# ADR-0009: Placeholder factory and polymorphic node proxy

Status: Accepted
Date: 2026-05-25
Accepted: 2026-05-28

## Context

ADR-0008 introduced `NodeKey` as a unified identifier for real and
placeholder nodes.  That resolved the naming problem but left an
architectural asymmetry in the **in-memory state layer**: real nodes
and placeholders take entirely different paths from creation through
save.

Real nodes flow through a single mechanism:

1. Bus discovery → `register_node` inserts a `NodeProxyHandle` into the
   backend Proxy Registry (keyed by `NodeID`).
2. SNIP/PIP queries + `read_all_config_values` populate the proxy.
3. At save time, `layout_capture` reads the proxy and writes a
   `NodeSnapshot` to disk.

Placeholders bypass that mechanism entirely:

1. A frontend store (`inMemoryPlaceholdersStore`) holds the placeholder
   identity and `profile_stem`.
2. A dedicated IPC (`build_placeholder_tree`) builds a CDI tree from a
   bundled profile — a separate code path from `get_node_tree`.
3. At save time, a `LayoutEditDelta::AddPlaceholderBoard` delta carries
   the full config tree, because the backend has no in-memory state to
   read.  The save command has a placeholder-specific arm that
   synthesizes a `NodeSnapshot` from the delta payload.
4. `replace_offline_changes` validates its parameter as a 12-hex
   `NodeID` via `NodeID::from_hex_string`.  Placeholder keys (UUID-
   shaped) crash this validation — the root cause of the S8.5 bug
   ("Save failed: Invalid NodeID hex string length: 44").

The interim fix (S8.5) made `stageDraftsForOfflineSave` skip placeholder
drafts so save wouldn't crash, but placeholder field edits silently
never persist.

This two-mechanism design forced every downstream module to ask "is this
a placeholder?" and branch: two staging filters, two cleanup methods,
two CDI-tree assembly paths, two delta variants for "add a node," and
`isPlaceholderKey` string-prefix checks scattered across 17+ call sites.

The insight is: **adding a placeholder and discovering a real node are
structurally the same operation** — populate an in-memory state holder
with identity, CDI, SNIP, and config.  The only difference is the data
source: the factory synthesizes what the bus would have read.

## Decision

### 1. Polymorphic `NodeProxyHandle`

The existing `NodeProxyHandle` (which today wraps only live-bus proxies)
becomes an enum:

```rust
enum NodeProxyHandle {
    Live(LiveNodeProxyHandle),
    Synthesized(SynthesizedNodeProxy),
}
```

`Live` wraps the existing CAN-connected proxy (renamed from
`NodeProxy` to `LiveNodeProxy`).  `Synthesized` is a passive holder of
factory-produced state: `node_key`, empty SNIP, bundled `CdiReference`,
pre-populated config (with all-zero EventId leaves), and
`profile_stem`.

Both variants expose the same method set (`node_key()`, `node_id()`,
`snip()`, `cdi_ref()`, `config_tree()`, `producer_identified_events()`).
Every read path (`get_node_tree`, save-time snapshot builder, etc.)
dispatches through these methods and does not know which variant it got.

**Why enum, not trait?** Two known, closed variants.  Exhaustive matching
catches missing cases at compile time; no dynamic dispatch overhead.

### 2. Registry generalization

The Proxy Registry generalizes from `HashMap<NodeID, NodeProxyHandle>`
to `HashMap<NodeKey, NodeProxyHandle>`.  This completes the ADR-0008
`NodeKey` migration into the last `NodeID`-keyed map in the backend.
Callers with a `NodeID` convert to `NodeKey` at the boundary.

### 3. Placeholder factory module

A new top-level backend module (`app/src-tauri/src/placeholder.rs`)
owns all placeholder construction logic:

- Mints `placeholder:<uuid>` node keys.
- Resolves bundled CDI from a `profile_stem`.
- Walks the CDI to find every EventId leaf and pre-populates `[0u8; 8]`
  (all-zero, matching the existing `is_placeholder_event_id` zero-prefix
  convention from the spec research).
- Produces a fully-valid `SynthesizedNodeProxy` and inserts it into the
  registry.

The factory is to "Add Placeholder" what bus discovery is to "Node
Appeared."  No other module knows the placeholder construction
conventions.

**Why top-level, not inside `layout/`?** The factory consumes profile/CDI
knowledge and produces a registry entry — neither is layout-layer logic.
Placing it inside `layout/` would re-couple the layers.

### 4. Layout layer becomes placeholder-agnostic

- `LayoutEditDelta::AddPlaceholderBoard` is deleted.
  `AddNode { node_id_hex: String }` generalizes to
  `AddNode { node_key: String }`.  One variant for "add a node."
- The save flow has one arm: for each `AddNode` delta, look up the
  `NodeProxyHandle` in the registry, build a `NodeSnapshot`, write to
  disk.  No species-branching.
- `replace_offline_changes` accepts `node_key: String` instead of
  validating as 12-hex `NodeID`.  This is the root-cause fix for the
  S8.5 crash.
- `NodeSnapshot` gains `profile_stem: Option<String>` (bundled CDI
  stem, `None` for real nodes) and
  `lifecycle: NodeSnapshotLifecycle` (`InMemory | Persisted`,
  skip-serialized — on disk it's tautologically `Persisted`).
  `validate()` enforces the typed invariant
  (`node_id: None` ⇒ `profile_stem: Some`) instead of sniffing the
  key prefix.

### 5. Frontend mirrors the unified backend

- `inMemoryPlaceholdersStore` is deleted.  The backend registry is the
  truth.
- `configChangesStore.commitForSave()` replaces
  `clearNonPlaceholderDrafts`.
- `stageDraftsForOfflineSave` has zero `isPlaceholderKey` filters.
- `saveLayoutOrchestrator` takes one `inMemorySnapshotKeys: Set<NodeKey>`
  input instead of separate `discoveredOnlyNodeIds` +
  `unsavedPlaceholders`.

### 6. UX gates use typed predicates

Frontend "is this a placeholder?" questions route through a typed
predicate (`snapshot.node_id === null` / `entry.isPlaceholder`) instead
of `isPlaceholderKey` string-prefix checks.  `isPlaceholderKey`
survives only where it's a legitimate encoding or transport concern:

- `configDraftOrchestrator.ts:38` — `flushDraftToBackend` transport
  skip (can't talk to something not on the bus).
- `utils/nodeRoster.ts` — canonicalization passthrough (dotted-hex
  normalization doesn't apply to UUID-shaped keys).
- `nodeRoster.svelte.ts` — internal partition into typed views.
- Backend: factory (minting), `filename_basis_for_key` (colon-escaping).

## Alternatives considered

### A. Parallel snapshot map on `ActiveLayoutContext`

Add `in_memory_snapshots: BTreeMap<NodeKey, NodeSnapshot>` to the
existing layout context.  The factory inserts there; the save flow reads
from there.

**Rejected.** This is the same "two parallel registries" problem in a new
shape.  Every lookup site must now check two maps; the "which map does
this node live in?" question reappears.  The existing Proxy Registry
already serves the in-memory-state-holder role — generalize it rather
than duplicating it.

### B. Snapshot-in-delta

`AddNode { snapshot: NodeSnapshot }` — the delta carries the complete
snapshot for both real and placeholder nodes.

**Rejected.** This breaks the intuition that a delta is a small mutation
record.  It creates two ways for a snapshot to land in the backend:
via delta payload and via proxy-to-snapshot conversion at save time.
Identity-only deltas are sufficient; the save flow reads state from the
registry.

### C. Frontend-only factory

The factory runs as a thin Rust function or even purely in TypeScript.
Frontend stores the synthesized state.

**Rejected.** This keeps the backend proxy registry ignorant of
placeholders, re-creating the asymmetry.  The backend is the authority
on node state; the frontend is a read-through view.

### D. Trait object (`Box<dyn NodeProxy>`)

`NodeProxyHandle` wraps a trait object instead of an enum.

**Rejected.** Two known, closed variants.  Enum gives exhaustive matching
and zero dynamic-dispatch overhead.  Traits are better for open sets of
implementors.

## Consequences

- **One mechanism for "a node the user is interacting with":** the
  Proxy Registry, populated by two sources (bus discovery, factory).
- **One save path, one staging path, one cleanup method:** no
  placeholder-specific arms anywhere in the layout, draft, or save
  flows.
- **`isPlaceholderKey` call-site count drops** from 17+ to ≤6, each in
  a documented encoding, transport, or minting role.
- **Factory is the single owner** of placeholder conventions (UUID
  minting, bundled CDI resolution, zero-EventId synthesis).  Adding a
  new board model requires only adding a bundled CDI + profile; no save
  or delta code changes.
- **The layout layer is node-agnostic.**  It persists snapshots and
  replays deltas without knowing what kind of node produced them.
- **Renames:** `NodeProxy` → `LiveNodeProxy`.  This is a one-time
  migration touching internal references only; the external-facing
  `NodeProxyHandle` name is unchanged.

## 2026-06-28 extension: NodeProxy scope narrowed to bus-session state (ADR-0015)

### Context

The slice-3a removals codified by [ADR-0015](0015-backend-layout-state-single-owner.md)
require scoping `LiveNodeProxy` to per-actor bus-session state only. The persistent
in-memory projection of an open layout (saved + captured CDI bytes, profile-annotated
trees, offline catalog inputs) is owned by `bowties_core::layout::state::LayoutState`;
any duplicate cache on `LiveNodeProxy` would re-introduce the R1/R2 save-time
data-loss bug class that ADR-0015 eliminates.

### Decision (narrowing of section 1 above)

`LiveNodeProxy` retains:

- Identity, transport handle, alias, our_alias, last_seen, last_verified, connection_status.
- `snip` / `snip_status` / `pip_flags` / `pip_status` plus their in-flight `*_waiters` dedup state — working state for the SNIP/PIP query actors.
- `config_values: HashMap<String, [u8; 8]>` and `config_tree: Option<NodeConfigTree>` — working buffers for in-progress bus operations (partial-read accumulators during `read_all_config_values`, `set_modified_value` pending-write tracking, per-space merge buffers during write phase).

`LiveNodeProxy` no longer holds:

- `cdi_data: Option<CdiData>` — along with the `ProxyMessage::GetCdiData` /
  `SetCdiData` variants, their handler arms, and the `LiveNodeProxyHandle::get_cdi_data`
  / `set_cdi_data` accessors. `LiveNodeProxy::snapshot()` emits `cdi: None`.
- `cdi_parsed: Option<lcc_rs::cdi::Cdi>` — along with the matching `ProxyMessage`
  variants and accessors. Parsed CDI is re-parsed on demand from `LayoutState`'s
  XML; if profiling shows a hot spot, lift the memo into `LayoutState` (see the
  ADR-0015 invariants).

`NodeProxyHandle::get_cdi_data` and `get_cdi_parsed` survive on the enum: for
`Live` they return `Ok(None)`; for `Synthesized` they return the proxy struct's
field. `set_cdi_data` and `set_cdi_parsed` are removed from the enum entirely —
callers route freshly-downloaded CDI through `LayoutState::record_captured`.

### Why placeholders keep their CDI on the proxy struct

`SynthesizedNodeProxy::cdi_data` / `cdi_parsed` remain populated by the placeholder
factory at construction time. Placeholders have **no `LayoutState` entry** until a
save promotes them — the in-memory home for an unsaved placeholder's bundled CDI is
the proxy struct itself. This asymmetry is principled, not a wart: synthesized
proxies are factory-produced passive holders (ADR-0009 sections 1, 3); their fields
*are* the truth, not a cache of it.

### Deferred consideration

Moving `config_tree` / `config_values` into `LayoutState` was considered and
deferred (see ADR-0015 "Option C"). The principle test — "is this a duplicate cache
of persistent data that the save flow could read out-of-sync?" — returns *no* for
these fields. They are working buffers consumed only by the per-actor mailbox; the
save flow's source is `LayoutState`, so they cannot drift into a data-loss bug.
Moving them would introduce a new concurrency surface (writeable in-flight target
for concurrent CDI reads) with no offsetting bug class prevented. Revisit only when
there is an actual driver.

## 2026-11-19 extension: bundle pairing enforced; profiles resolve by declared identity

Issue #30: on 0.4.0 every RR-CirKits entry in the placeholder picker failed with
`BundledCdiNotFound`. The picker lists every bundled `*.profile.yaml`, but only the
TurnoutBoss `<stem>.cdi.xml` had ever been committed. Section 2's rule ("adding a new
board model requires only adding a bundled CDI + profile") was stated but never
enforced against the shipped `profiles/` directory.

The same investigation found a second, older defect. Profile resolution
(`profile/loader.rs::load_profile`) rebuilt a filename from the CDI `<identification>`
using a sanitizer, `make_profile_filename`. The bundled TurnoutBoss stem
`Mustangpeak-Engineering_TurnoutBoss` used the space→`-` convention from Spec 014
research.md, which was never implemented. The sanitizer produces
`Mustangpeak_Engineering_TurnoutBoss`, so real and placeholder TurnoutBoss nodes never
received their profile overlay, and nothing reported it.

Decisions:

- **Profiles resolve by declared identity.** `load_profile` scans the search dirs'
  `*.profile.yaml` and matches each file's `nodeType` (manufacturer, model) against the
  CDI identity with `make_profile_key`, the normalizer that `ProfileCache` already uses.
  The first search dir wins; within a dir, files are taken in sorted filename order.
  The filename is no longer an identity encoding.
- **The profile stem is the placeholder key only.** It remains the stable,
  persisted board-model identity for placeholders (Spec 014 FR-019: `profileStem`,
  bundled-CDI `cacheKey`). It is not re-derived from the CDI, so renaming bundle
  files is never needed to fix profile matching, and saved layouts are not stranded.
  `RR-CirKits_Inc._Signal-LCC.cdi.xml` (rev-C7c), `RR-CirKits_Tower-LCC.cdi.xml` (rev-C7)
  and `RR-CirKits_Inc._Tower-LCC+Q.cdi.xml` (v1.15) are now bundled.
- **Bundle integrity is test-enforced.** A loader test walks the real
  `app/src-tauri/profiles/` directory through the production picker listing and the
  production factory loader. It requires that every listed stem has a loadable CDI,
  that the CDI's identity resolves back to that same profile, and that no two bundled
  profiles declare the same `nodeType` key.

Rejected: renaming the TurnoutBoss bundle to match the sanitizer (breaks persisted
`profileStem` values and would need a permanent legacy alias); changing the sanitizer
(breaks the `RR-CirKits, Inc.` mapping); filtering the picker to profile+CDI pairs
(turns a clear error into a silent omission; no supported workflow needs it yet).
*The last rejection is superseded by the 2026-12-24 extension below.*

## 2026-12-24 extension: a bundled CDI is what offers a board as a placeholder

Spec 023 bundles profiles for the TCS LT-50, CS-105 and B-106 only to mark their live
Status fields read-only. Bowties does not offer these boards as placeholders. That is the
workflow the previous extension said did not exist yet.

Decisions:

- **Having a profile and offering a placeholder are separate decisions.** A profile
  annotates a board wherever its CDI identity matches. Bundling `<stem>.cdi.xml` beside
  the profile is the decision to offer the board in the Add board picker.
- **The picker lists only profiles with a bundled CDI.** Identity lookup
  (`find_profile_path_by_identity`) is not filtered, so profiles without one still
  annotate real and saved boards.
- **A forgotten CDI still fails, in the repo.** The bundle-integrity test names the
  profiles that intentionally have no CDI. Any other profile without one fails the test,
  which keeps the protection issue #30 called for.

Accepted limit: in an installed copy, deleting a CDI file removes that board from the
picker without a message.

Rejected: a key in the profile that declares it is not a placeholder (a second statement
of what the bundled files already say); bundling the TCS CDIs (offers placeholders nobody
asked for, each tied to one firmware version).

## 2026-12-24 extension: the live proxy holds a board's live values (Spec 023 S5)

Values of fields that a profile excludes from the layout are bus-session state, so
`LiveNodeProxy` holds them (`LiveValues`). A complete read replaces them whole. They are
cleared when the board is marked not responding or restarts, and they end with the proxy on
disconnect or when Refresh removes the board. A synthesized proxy has none. ADR-0015
(2026-12-24 extension) has the rule for which fields these are and the rejected alternatives.

## Invariants

Structured testable rules for the `/design` audit. Each invariant resolves to
OK / Drift / Unknown with file:line evidence.

- `NodeProxyHandle` is an enum of `Live(LiveNodeProxyHandle)` and `Synthesized(SynthesizedNodeProxy)`. New node-state kinds (e.g., a future "shadow" or "offline-twin" variant) require extending this enum, not adding a parallel registry. Audit: grep for `enum NodeProxyHandle` — single declaration in `bowties-core/src/node_proxy.rs`.
- The Proxy Registry (`NodeRegistry`) is keyed by `NodeKey`, not `NodeID`. Real-node lookups convert to `NodeKey` at the boundary. Audit: grep for `HashMap<NodeID,` / `BTreeMap<NodeID,` in `bowties-core/` and `app/src-tauri/`.
- `LiveNodeProxy` does NOT hold `cdi_data` or `cdi_parsed`. `LiveNodeProxy::snapshot()` emits `cdi: None`. `NodeProxyHandle::set_cdi_data` and `set_cdi_parsed` do not exist on the enum. CDI for live nodes lives in `LayoutState` (ADR-0015). Audit: grep `bowties-core/src/node_proxy.rs` for `cdi_data` outside the `SynthesizedNodeProxy` struct + the `Synthesized` arm of `NodeProxyHandle::get_cdi_data`; grep `app/src-tauri/` for `set_cdi_data` / `set_cdi_parsed` — must return zero matches.
- `SynthesizedNodeProxy::cdi_data` and `cdi_parsed` ARE the source of truth for an unsaved placeholder's CDI. Placeholder reconstitution + the factory write these; readers route through `NodeProxyHandle::get_cdi_data` / `get_cdi_parsed`'s `Synthesized` arm. Audit: grep for `SynthesizedNodeProxy { ... cdi_data:` construction sites — only the factory (`placeholder.rs::synthesize` + `reconstitute`) is legitimate.
- The placeholder factory (`app/src-tauri/src/placeholder.rs`) is the single owner of placeholder construction: UUID minting, bundled-CDI resolution, EventId-zero pre-population, profile overlay. No other module mints `placeholder:<uuid>` keys or builds a `SynthesizedNodeProxy`. Audit: grep for `placeholder:` literal prefix construction; grep for `SynthesizedNodeProxy {` — only `placeholder.rs` is legitimate.
- The Add board picker lists a bundled profile if and only if `<stem>.cdi.xml` is bundled too, and only the profiles named in the bundle-integrity test may lack one. Identity lookup is never filtered by CDI presence. Audit: `list_bundled_profiles_in_dirs`, `find_profile_path_by_identity` and the bundle-integrity test in `app/src-tauri/src/profile/loader.rs`.
- `NodeSnapshot.validate()` enforces the typed invariant `node_id: None ⇒ profile_stem: Some`; the layout layer does not sniff key prefixes. Audit: grep for `node_key.starts_with("placeholder:")` outside `node_key.rs` and the encoding / transport carve-outs documented in section 6.
