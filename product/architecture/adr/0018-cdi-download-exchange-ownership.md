# ADR-0018 — CDI download exchange ownership + peer-cleanup contract

**Status**: Accepted
**Date**: 2026-07-08
**Related**: [ADR-0015](0015-backend-layout-state-single-owner.md), [ADR-0016](0016-per-peer-session-actor.md), [ADR-0017](0017-transport-health-bounded-writer.md)
**Slice**: [specs/019-peer-session-refactor/slices.md — S3](../../../specs/019-peer-session-refactor/slices.md)

## Context

The CDI download path was the last place in the codebase where a
per-exchange state machine (`datagram_read_exchange` free function + a CDI
chunk loop in `discovery::LccConnection::read_cdi_with_handle`) ran on the
shared transport without the peer-session actor's guarantees. Three shapes
converged there:

1. **Runtime-guarded serialisation.** `bowties-core::cdi_inflight::CdiInflightRegistry`
   held a `Mutex<HashSet<NodeID>>` at the Tauri command boundary to reject
   a second `download_cdi` call for the same node with `CdiDownloadInProgress`.
   The invariant was defended by a runtime check every call, not by the
   type system or the ownership of the exchange.

2. **Global cancel atomic.** `AppState.cdi_download_cancel: Arc<AtomicBool>` was
   flipped by the `cancel_cdi_download` Tauri command; the chunk loop
   polled it between chunks. The atomic was global (no `NodeID`), so
   cancellation could only mean "cancel whatever CDI is running".

3. **No peer-cleanup on our failure.** On our timeout, the exchange
   returned to the app layer with `Error::Timeout`, but the peer never saw
   a `TerminateDueToError`. SPROG-brand nodes interpreted our silence as
   "still waiting" and continued to emit `DatagramRejected 0x2020`
   ("resend OK") for the abandoned request, storming the transport until
   the peer's own timeout expired. `OptionalInteractionRejected`
   (TN-9.7.3.2 §3.4) from the peer was silently coalesced with our timeout
   into a generic `Error::Timeout` — the terminal semantic was lost.

The immediate SPROG regression could have been patched by adding a
`TerminateDueToError` emission in the free function's timeout arm, but
that would have left every other cross-cutting protocol event (mid-exchange
`PeerReinitialised`, `AliasChanged`, `TransportHealth::Wedged`,
`PeerCommand::Cancel`) split between the free function and the actor.
S3's boundary decision was to **finish** the actor: migrate the CDI
state machine into `ActiveExchange::CdiDownload` so a single seam owns
every failure and cleanup class for every protocol on every peer.

## Decision

### D1 — CDI state-machine location: ported into the actor

The CDI datagram-exchange state machine lives inside
`PeerSession::ActiveExchange::CdiDownload`, extending the pattern S2
established for SNIP + PIP. This adds these responsibilities to the
per-peer actor:

- **Chunk request / reply loop.** `send_next_chunk_request` builds a
  `MemoryConfigCmd::build_read` datagram for address space 0xFF, sends
  every constituent GridConnect frame through `TransportHandle::send`,
  refreshes the per-chunk deadline, and resets the reassembler.
- **Reply reassembly.** `on_cdi_frame` routes inbound datagram frames
  through `DatagramAssembler`; on a complete reply datagram it ACKs (sole
  ACK owner per ADR-0016), parses the memory-config reply, advances the
  address cursor, and either issues the next chunk or completes the
  exchange.
- **DR-with-resend-OK retry.** `MTI::DatagramRejected` with bit 12 set
  (`0x2000`) increments the per-chunk retry counter and re-sends the
  current chunk. Cap = `config.max_retries` (default 3). On cap exhaustion,
  the session emits `TerminateDueToError` and completes with
  `PeerError::Rejected`.
- **OIR-terminal classification.** `MTI::OptionalInteractionRejected`
  ends the exchange with `PeerError::Rejected { mti: <wrapped>, code }`
  per TN-9.7.3.2 §3.4. `mti` is the wrapped MTI decoded from the OIR
  payload (first 2 bytes after the destination alias); `code` is the
  error code (next 2 bytes).
- **Per-chunk timeout.** The `run()` `select!` sleeps until the
  `ActiveExchange::CdiDownload.deadline`. On expiry the session emits
  `TerminateDueToError` and completes with `PeerError::Timeout`.
- **Short-read + null-terminator termination.** A reply chunk containing
  a `0x00` byte or with `len == 0` terminates the exchange successfully;
  a peer `error_code == 0x1082` ("address out of bounds") is also
  treated as clean termination.

Consequence: mid-exchange cross-cutting events (`PeerReinitialised`,
`AliasChanged`, `Wedged`, `Cancel`) already dispatched by the actor's
existing arms now automatically apply to CDI without any new plumbing.
The "concurrent CDI downloads on one peer" bug shape becomes
structurally unrepresentable (the actor holds `Option<ActiveExchange>`
— only one at a time). "TerminateDueToError emitted twice on a single
failure" also becomes structurally unrepresentable (a single
`emit_terminate_due_to_error` call in the abort/deadline path per
exchange termination).

### D2 — CDI progress surface: return-on-completion

`PeerSessionHandle::download_cdi` takes no `broadcast::Sender<CdiProgress>`
argument and there is no matching Tauri `cdi-progress` event. Instead, it
returns:

```rust
pub struct CdiCompletion {
    pub bytes: Vec<u8>,
    pub stats: CdiStats,
}
pub struct CdiStats {
    pub total_bytes: usize,
    pub chunks: usize,
    pub chunk_durations_ms: Vec<u32>,
    pub total_retries: usize,
    pub total_duration_ms: u64,
}
```

Rationale: no consumer of a `CdiProgress` event exists today. Adding a
public API surface without a consumer would constrain the future
frontend-streaming feature's design (Clarification 2026-07-05 deferred
frontend streaming to a follow-up). `GetCdiXmlResponse` at the Tauri
boundary is preserved (FR-018); `diag_stats.cdi_downloads` recording
uses fields that mirror the new `CdiStats` shape 1:1.

### `TerminateDueToError` emission policy

The session emits `TerminateDueToError` addressed to the peer **exactly
once** per exchange when the exchange terminates due to our fault on a
live wire:

| Failure class | Emit cleanup? |
|---|---|
| `PeerError::Timeout` (per-chunk deadline)             | Yes |
| `PeerError::Cancelled` (`PeerCommand::Cancel`)         | Yes |
| `PeerError::Rejected` (DR cap exhaustion or OIR)       | Yes |
| `PeerError::TransportUnhealthy` (mid-exchange Wedged)  | **No** — wire is dead (ADR-0017 D1) |
| `PeerError::PeerReinitialised`                         | No — peer already released exchange state |
| `PeerError::AliasChanged`                              | No — same rationale |
| `PeerError::Protocol` (broadcast Lagged, parse error)  | Case-by-case; today: not emitted (D3 rationale) |
| Reassembly error (invalid datagram sequence)          | Yes — the peer thinks we're still receiving |

The error code payload for `TerminateDueToError` uses `0x0200`
("temporary error, no additional information") for our-side timeouts
and cancels, and forwards the peer's own error code for
peer-initiated rejections.

### `CdiInflightRegistry` retirement

`bowties-core::cdi_inflight::CdiInflightRegistry` and `CdiInflightGuard`
are deleted. The invariant "one CDI download in flight per peer" is now
structural — the actor holds `Option<ActiveExchange>`, and a second
`PeerCommand::DownloadCdi` while the current exchange is active is
queued FIFO in `cdi_pending: VecDeque<(MemoryReadConfig, oneshot::Sender<CdiResult>)>`
until the current exchange completes. `AppState::cdi_inflight` and
`AppState::cdi_download_cancel` fields are removed.

`cancel_cdi_download` is rewired to snapshot every `PeerSessionHandle`
from the registry and dispatch `PeerCommand::Cancel` to each,
preserving the pre-refactor global-cancel semantic without an
`AtomicBool` at the app layer (S3 T6 sub-decision (ii)).

## Consequences

**Positive**:

- SPROG CDI regression: the peer-cleanup contract stops the
  `DatagramRejected 0x2020` bursts *after* a timeout (our timeout emits
  `TerminateDueToError`, so the peer releases its exchange state). **This did
  NOT close the SPROG download failure — see the 2026-07-18 root-cause
  correction extension below; the true root cause was a serial `\r\n` framing
  bug, fixed independently. This bullet's mechanism reduces the blast radius of
  a timeout; it is not the SPROG fix.**
- OIR becomes a first-class terminal event with wrapped-MTI decode.
- Every cross-cutting event (`PeerReinitialised`, `AliasChanged`,
  `Wedged`, `Cancel`) that S2 added for SNIP+PIP now automatically
  applies to CDI — no new per-protocol plumbing.
- Per-peer FIFO serialisation and single-active-exchange are
  structural, not runtime-guarded.
- The Tauri command surface is preserved: `download_cdi` returns
  `GetCdiXmlResponse` unchanged; `cancel_cdi_download` still takes no
  arguments; `diag_stats.cdi_downloads` recording preserved.

**Negative**:

- `PeerError::Rejected.mti` widened from `u16` to `u32` to hold the
  full 17-bit MTI value from `MTI::value()`. Serialised wire shape
  changes for that variant, but no external consumer of the variant
  exists today (S2 shipped without any code populating it).
- `discovery::read_cdi_cancellable_with_stats` is deprecated (retained
  as a compatibility shim for external `LccConnection` consumers;
  retired in S5).
- The peer-cleanup emission uses `TransportHandle::send` (mpsc-buffered
  writer). On a slow serial gateway serving multiple peers concurrently,
  the emission can be delayed behind unrelated queued frames. This is
  the same trade-off S2 accepted for SNIP+PIP; if a future performance
  audit shows the delay costs enough peer-cleanup latency to matter,
  the emit path can be swapped to `send_direct` in a targeted change
  (documented here as a known lever).

## Alternatives considered

**Option A′ — Retain `datagram_read_exchange`, add `TerminateDueToError` at its call sites.**
Rejected: leaves the exchange lifecycle split between the free function
and the actor. Every cross-cutting event that S2 centralised in the
actor would need a new "poke the free function to abort" arm. Would
have to be redone in S4 (config r/w) and S6 (event_router).

**Option B′ — Emit `CdiProgress` via a `broadcast::Sender` argument.**
Rejected: no consumer today; the frontend already renders progress
from diagnostics. Adding the API would constrain the future streaming
feature's design without solving a current problem.

**Option C′ — Keep `CdiInflightRegistry` as a belt-and-braces guard.**
Rejected: the structural invariant supersedes the runtime check. Two
layers defending the same invariant is a documented anti-pattern
(ADR-0016 §Alternatives considered).

## Cross-references

- **ADR-0015** — `LayoutState.record_captured(node_id, CapturedNode { cdi_xml: Some(bytes), .. })`
  contract preserved: `commands/cdi.rs::download_cdi` still records
  the captured CDI after successful acquisition.
- **ADR-0016** — extends `§ Invariants` with "CDI exchange lives inside
  `ActiveExchange::CdiDownload`"; upholds single-ACK-owner + single-active-
  exchange invariants for CDI.
- **ADR-0017** — mid-exchange `Wedged` abort skips cleanup emission
  (same rationale as SNIP/PIP: the wire is dead).

## References

- OpenLCB Standard 9.7.2.1 — `TerminateDueToError` obligation on our
  failure.
- OpenLCB Technical Note 9.7.3.2 §3.4 — `OptionalInteractionRejected`
  terminal semantics with wrapped MTI.
- `lcc-rs/src/peer_session.rs` — implementation.
- `lcc-rs/tests/peer_session_cdi.rs` — behavioural pinning tests
  (a)–(g) per S3-T1.
- `app/src-tauri/src/commands/cdi.rs` — thin intent-translator rewrite.

## 2026-07-14 extension: Reply-identity invariant + assembler-error recovery

**Problem observed.** Re-downloading CDI from a real peer (`Blocks
Detection`, alias `0x3AE`) via a **SPROG USB-LCC serial adapter**
fails partway through with `CDI datagram reassembly failed: Protocol
error: DatagramMiddle from unknown source 3AE`. The same peer via an
**RR-CirKits Buffer LCC** succeeds. All 8 S3 integration tests pass —
the mock transport in tests injects frames one-at-a-time via a
controlled API and does not exercise stale/duplicate/interleaved
frames the way slow-serial hardware does.

**Root cause.** The S3 port moved the CDI exchange into
`PeerSession` but left the exchange without an explicit **reply-
identity contract** — nothing verified that a reply belonged to the
request currently in flight. The legacy `datagram_read_exchange` had
two defenses at [lcc-rs/src/datagram_reader.rs:249-268](lcc-rs/src/datagram_reader.rs):
(a) stale-reply detection via echoed-address comparison, and (b)
assembler-error recovery (ACK + re-arm rather than fatal). Both were
dropped without transferring ownership. Under slow-serial pressure a
residual/retransmitted/interleaved reply from a prior request
generation reaches `on_cdi_frame` when `send_next_chunk_request` has
just reset the assembler → `DatagramMiddle` arrives without its
preceding `First` in the current assembler → previous code fatally
errored the exchange and emitted `TerminateDueToError(0x0200)`.

**Contract added.** `PeerSession` becomes the single owner of exchange
reply-identity, not just cursor state. Two changes in
[lcc-rs/src/peer_session.rs::on_cdi_frame](lcc-rs/src/peer_session.rs):

1. **Reply-address check** (on `ReadReply::Success`). Destructure
   `address` from the parsed reply; compare against
   `active.address_cursor`. On mismatch: ACK already sent above,
   discard the reply content (do not extend `assembled`, do not
   advance cursor), do not `send_next_chunk_request`, do not
   `complete_cdi`. The exchange stays in-flight; the next legitimate
   reply reaches this point again.

2. **Recoverable assembler-error path**. On
   `assembler.handle_frame(...) → Err(_)`, call
   `assembler.clear_source(self.alias)` to reset the in-progress
   buffer for the peer, and return. Do NOT emit
   `TerminateDueToError` — the peer did nothing fatally wrong; a
   stray/residual frame reached us. The exchange stays in-flight; the
   next legitimate `DatagramFirst` re-establishes state.

Both changes preserve the peer-cleanup contract in §
"`TerminateDueToError` emission policy": timeout, cancel, DR-terminal,
OIR-terminal, and other our-fault classes still emit `TDE` exactly
once. Only the stale-reply and stale-Middle classes now recover
silently.

**Rejected alternatives** (per architecture-first-fix analysis):
- **Loosen `DatagramAssembler::handle_frame` `Err` to a warning +
  continue** — cannot honestly name a regression class prevented;
  suppresses the symptom without owning stale-reply detection
  anywhere. Stopgap.
- **Narrow `DatagramAssembler` to a per-exchange, single-source
  reassembler** — legitimate deepening of the assembler contract
  (Depth / SOLID/ISP / YAGNI), but does NOT prevent the observed bug
  because a stale reply from the SAME peer still fires the same class
  of error. Deferred as a follow-up.
- **Reinstate `CdiInflightRegistry` or app-layer mutex** — reverses
  the S3 structural decision.

**Test coverage** (added to `lcc-rs/tests/peer_session_cdi.rs`):
- `cdi_mismatched_reply_address_is_acked_and_discarded_no_fatal` —
  peer replies with `ReadReply.address` that does not match
  `address_cursor`; session ACKs, discards, does not advance, does
  not error, resumes on the next legitimate reply.
- `cdi_stale_datagram_middle_from_peer_is_recoverable` — extra
  `DatagramMiddle` after chunk N's Final and before chunk N+1's
  First; session recovers via `clear_source` and does not emit
  `TerminateDueToError`.

Suite: 10 CDI integration tests passing (8 pre-existing + 2 new).

**Follow-up** (deferred, captured for future work):
- Narrow `DatagramAssembler` API to single-source-per-instance since
  it lives inside a per-peer session — the multi-source HashMap is
  dead-code inheritance from the shared free-function era. Governed
  by `aiwiki/seams.md § Peer Session Ownership` if promoted to work.
- If `lcc-rs` grows a diagnostic emitter, the recoverable assembler-
  error path should emit a "stale-datagram-frame-discarded" event so
  operators can see how often SPROG-class residuals fire in the wild.
  Silent recovery today.

## 2026-07-18 extension: Config read/write exchange ownership (S4)

**Context.** S4 closed a data-loss regression: config read/write reached a
peer's alias-keyed `DatagramAssembler` on the bare `TransportHandle`
(`LccConnection::batch_reader` / `read_memory` / `write_memory`), un-serialized
against a concurrent `download_cdi` running inside the actor. The two paths
interleaved into one buffer → duplicate `DatagramReceivedOk` ACKs (52 ACKs for
~27 reply datagrams observed on a RR-CirKits Tower-LCC), cursor collision, and a
partial CDI that clobbered a good cached file. Root cause: the datagram memory
exchange (ACK obligation, reassembly cursor) was owned by the app layer on an
un-serialized handle, violating ADR-0016 "single ACK owner / single active
exchange per peer".

**Decision — D1=A (single-datagram exchange primitives in the actor).** The
per-peer actor gains two first-class exchanges:

- `PeerCommand::ReadMemory { space, address, count, timeout_ms, reply }` →
  `ActiveExchange::MemoryRead` — one memory-config read datagram round-trip
  (arbitrary address space via `AddressSpace::from_u8`), reply-identity guarded,
  sole-ACK-owner, returns `(Vec<u8>, MemoryReadTiming)`.
- `PeerCommand::WriteMemory { space, address, data, timeout_ms, reply }` →
  `ActiveExchange::MemoryWrite` — RequestWithNoReply pattern (`DatagramReceivedOk`
  = success), resend-OK DR retry to `WRITE_MEMORY_MAX_RETRIES`, `>64`-byte
  payloads chunked by `PeerSessionHandle::write_memory` into sequential single
  datagrams.

Both are wired into every actor match arm (`run()` deadline, `handle_command`,
`handle_inbound_frame`, `handle_inbound_lag` bounded recovery, `handle_deadline`,
`abort_active` fault-nature cleanup gate, `drain_parked_after_completion`
unified `mem_pending` FIFO). This extends ADR-0016 §Invariants: **every memory
exchange to a peer — CDI, config read, config write — is a first-class
`ActiveExchange` serialized behind the single per-peer FIFO.** The
CDI-element-driven batch planning (`build_read_plan`, batching, `fill_short_reply`
continuation, per-element parsing, progress) stays app-side in
`commands/cdi.rs` — it is a CDI/app concern, not protocol.

**Rejected — B** (full multi-descriptor batch exchange in `lcc-rs`): drags
CDI-element-driven batch grouping into the protocol library, a Locality
violation ADR-0016 draws an explicit boundary against, and still would not cover
the single-read/write/sync_panel paths. **Rejected — C** (opaque `BatchReader`
sub-loop inside the actor): bypasses the `select!` loop for the whole read, so a
`Wedged`/lag would be unobservable until the per-batch timeout — reintroducing
the ADR-0017 "unobservable multi-second hang" class.

**Decision — D2=ii (full interleave-class closure).** All bare-handle memory
call sites now dispatch via `AppState::peer_session(node_id)` (the single DRY
resolver): `commands/cdi.rs` (`read_config_value`, `read_all_config_values`,
`read_memory_with_retry`, `write_config_value` + 2 more write sites) **and**
`commands/sync_panel.rs` (targeted read + write). The dead `BatchReader` /
`BatchReadResult` / `batch_reader` / `batch_reader_with_config` are deleted from
`lcc-rs::discovery`; `read_memory` / `read_memory_timed` / `write_memory` and the
plain `BatchReadDescriptor` data struct are retained. `send_update_complete`
stays on the bare connection — it is not a read/write primitive.

**Fix 2 — CDI cache-write guard (app-layer).** `is_usable_cdi(&str)`
(`MIN_USABLE_CDI_BYTES = 64`, non-empty, contains `</cdi>`) gates the cache
write: `write_cdi_to_cache` refuses to overwrite a good cache with an invalid
payload, and `download_cdi` surfaces a short/partial read as `RetrievalFailed`
**before** `record_captured` or cache write. Even after serialization removes the
interleave root cause, a legitimately-failed read must never destroy a good
cached CDI. The guard is app-layer because "what counts as a usable cached CDI"
is a Bowties concern (ADR-0015 capture invariant preserved).

**Test coverage** (`lcc-rs/tests/peer_session_config.rs`, 7 tests):
`read_memory_returns_bytes_and_timing`, `write_memory_completes_on_datagram_received_ok`,
`two_concurrent_reads_serialise_no_interleave` (FIFO ordering),
`concurrent_cdi_and_read_no_interleave_one_ack_each` (the 2026-07-18 regression —
exactly one ACK per reply, no cross-contamination), `read_memory_timeout_emits_one_terminate_due_to_error`,
`read_memory_oir_returns_rejected`, `read_memory_wedged_returns_transport_unhealthy_without_cleanup`.
Fix 2: 7 unit tests in `commands/cdi.rs` `cdi_cache_guard_tests`.

**Hardware-deferred ACs**: "bytes identical to pre-refactor on a modulino" and
"values persist on the node" are covered structurally by the mock-transport
tests; confirmable only on hardware.

## 2026-07-18 extension: SPROG CDI root-cause correction (spec 019 S10)

**Correction.** The original Context and the "Positive" Consequences bullet of
this ADR attributed the SPROG USB-LCC CDI regression to the ownership gaps this
refactor closes ("closed by construction"). **That attribution is wrong.** The
SPROG download failure was a serial **`\r\n` framing bug**: Bowties appended
CR/LF after every `;`-terminated GridConnect frame on serial, while JMRI (the
reference implementation these adapters target) sends none. SPROG USB-LCC v1.4's
changed FTDI buffer handling cannot tolerate the extra bytes/frame under CDI
load (most likely a PIC UART RX overrun → `OERR` → reception halts until power
cycle). Removing the trailing bytes fixed it completely — `cdi-probe` 10/10 at
`--post-ack-delay-ms 0`, 0 retries, no power cycle — **independent of this
refactor** (S3 never touches serial framing). The fix lives in
[gridconnect_serial.rs](../../../lcc-rs/src/transport/gridconnect_serial.rs)
(`send()` on both the `LccTransport` and `TransportWriter` paths emits the
`;`-terminated frame with no trailing CR/LF on serial; TCP GridConnect hubs are
line-oriented and legitimately keep `\n`).

**What S3 actually contributes.** The peer-cleanup contract
(`TerminateDueToError` on our-fault termination), single ACK owner per peer,
OIR-terminal handling, and per-peer FIFO serialisation are all real, independent
correctness improvements. Several of the pre-refactor defects (duplicate ACKs,
the mystery mid-flight read, the second SNIP+PIP burst) put **extra frames on
the wire**, so they almost certainly *compounded* the SPROG framing failure —
the refactor reduces wire pressure and stops the `DatagramRejected 0x2020`
bursts that follow a timeout. But S3's value is architectural blast-radius
reduction, **not** the SPROG root-cause fix.

**Why this correction matters.** Left uncorrected, this ADR would teach the next
maintainer the same wrong causal model (concurrency/ownership = the SPROG bug)
that motivated the refactor — a model the 2026-07-18 investigation disproved
(JMRI itself uses concurrent tx/rx threads and RTS/CTS at 460800; our
concurrency and flow control match the reference).

**References.** [../../../temp/SESSION-HANDOFF-2026-07-18.md](../../../temp/SESSION-HANDOFF-2026-07-18.md)
(full analysis + scorecard); ADR-0017 §2026-07-18 extension (transport-model
ownership); the S3 Behavior Summary + AC1 corrections in
[../../../specs/019-peer-session-refactor/slices.md](../../../specs/019-peer-session-refactor/slices.md).

## 2026-07-25 extension: Peer-cleanup contract narrowed — no TDE on peer-initiated terminals (JMRI alignment)

**Problem.** The peer-cleanup contract table above lists
`PeerError::Rejected (DR cap exhaustion or OIR)` as **Yes** for TDE
emission. Under [ADR-0019](0019-jmri-as-primary-compatibility-target.md)
(2026-07-23), `OpenLCB_Java` never emits `TerminateDueToError` anywhere
— including after OIR, non-resend `DatagramRejected`, memory-config
`ReadReply::Failed`, or its own `MAX_TRIES = 3` retry-cap-exhaustion.
Bowties emitting TDE at these seams is a divergence from the reference
implementation that real peers (only ever tested against JMRI) may
not tolerate.

**Decision.** The peer-cleanup contract distinguishes
**our-fault-live-wire** (TDE required) from **peer-initiated terminal**
(no TDE). The table is rewritten:

| Failure class                                                                     | Emit cleanup? |
|-----------------------------------------------------------------------------------|---------------|
| `PeerError::Timeout` (per-chunk deadline, our-side)                               | Yes           |
| `PeerError::Cancelled` (`PeerCommand::Cancel`)                                    | Yes           |
| `PeerError::Protocol` (lag-recovery exhaustion, local reply-parse failure)        | Yes           |
| `PeerError::Rejected` from OIR                                                    | **No** — peer-initiated terminal; peer already released state (JMRI alignment, ADR-0019) |
| `PeerError::Rejected` from non-resend DR (bit 0x1000 clear)                       | **No** — same rationale |
| `PeerError::Rejected` from write-path retry-cap-exhaustion (`WRITE_MEMORY_MAX_RETRIES`) | **No** — mirrors JMRI `MemoryConfigurationService MAX_TRIES = 3` (which also emits nothing) |
| `PeerError::Rejected` from `ReadReply::Failed` (peer-reported read error)         | **No** — peer-initiated terminal; peer completed its reply |
| `PeerError::TransportUnhealthy` (mid-exchange `Wedged`)                           | **No** — wire is dead (ADR-0017 D1) |
| `PeerError::PeerReinitialised`                                                    | No — peer already released exchange state |
| `PeerError::AliasChanged`                                                         | No — same rationale |
| Reassembly error / assembled-size-exceeds-limit (local decode failure)            | Yes — the peer thinks we're still receiving |

The TDE error-code payload conventions are unchanged: `0x0200` for
our-side timeouts / cancels / lag-exhaustion, and forwarding the peer's
own error code where applicable — the surface just narrows to the
our-fault-live-wire class.

The `PeerError::is_our_fault_live_wire` classifier is unchanged (its
`Rejected` arm is dead against the current call graph — every removed
emit was inline, not routed through `abort_active`). If a future
refactor consolidates the inline emits into `abort_active`, that
refactor is the correct place to prune the classifier arm; the
narrowing does not force the pruning now.

**Rationale.** Consistent with
[ADR-0016 §2026-07-25 extension](0016-per-peer-session-actor.md) which
narrows Invariant #7 in lockstep. Applies the same reasoning uniformly
across every peer-initiated-terminal message class in the peer_session
seam (OIR + non-resend DR + `ReadReply::Failed` + retry-cap-exhaustion)
rather than narrowing OIR alone and leaving sibling seams divergent.

**Behaviour retained** (SPROG regression class): our-side timeouts
still emit TDE via `handle_deadline` — the exact code path the
original ADR-0016 D2 / ADR-0018 §Peer-cleanup contract was designed to
close remains intact. `handle_deadline`'s three sites
(CDI / read / write timeout) are untouched.

**Call-site inventory** — nine remaining `emit_terminate_due_to_error`
callers, all in the retained our-fault-live-wire class:

1. `on_cdi_frame` reply-parse failure (local decode error)
2. `on_cdi_frame` assembled-size-exceeds-limit local guard
3. `on_memory_read_frame` reply-parse failure (local decode error)
4. `handle_deadline` `CdiDownload` timeout
5. `handle_deadline` `MemoryRead` timeout
6. `handle_deadline` `MemoryWrite` timeout
7. `abort_active` `CdiDownload` (gated by `is_our_fault_live_wire`)
8. `abort_active` `MemoryRead` (same gate)
9. `abort_active` `MemoryWrite` (same gate)

**Test pattern.** See [ADR-0016 §2026-07-25 extension](0016-per-peer-session-actor.md)
"Test pattern" — full `cargo test --manifest-path lcc-rs/Cargo.toml`
green; peer-initiated-terminal tests renamed to `..._no_tde` with
`== 0` assertions; timeout / cancel / lag-recovery tests unchanged
and passing.

**Follow-up.** OIR-with-temporary-error-flag (`code & 0x2000`) retry
parity with JMRI's `MimicNodeStore.handleOptionalIntRejected` remains
open ("Fix C" from the same architectural analysis). It is a separate
`/bugfix` under ADR-0019 that will extend the same three OIR branches
without unwinding this decision.

## 2026-12-23 extension: Config bytes are handed on as a memory image

**Problem.** Config reads are split into requests of at most 64 bytes. The read stage passed its result on as a map with one entry per request, and the tree builder took one entry as one field. Strings over 64 bytes, such as the 256-byte Tower LCC+Q Conditionals, were cut to their first 64 bytes in the tree and the saved layout, although the read was complete. The Sync Panel separately capped its read at 64 bytes. Because a write covers the whole field, editing the shortened text erased the rest on the node.

**Decision.** `bowties_core::memory_image::MemoryImage` is the only form in which raw config bytes leave a reader. Readers insert bytes in any chunk size. Consumers ask for a range and get all of it or nothing. The first read, the re-read and Sync Panel classification all use it, and Spec 020 E4 readback should too. This mirrors OpenLCB_Java `MemorySpaceCache` (ADR-0019). On-wire requests stay at 64 bytes or less; Sync Panel classification now sends as many as the field needs and continues after short replies.

**Rejected.**

- Joining chunks inside the tree builder: leaves the Sync Panel comparing 64 bytes with a full baseline.
- Keeping the map, with one whole-field entry per element by convention: an unstated convention is what failed.

**Consequence.** Layouts saved by 0.4.2 or earlier keep the shortened text until the node is re-read and the layout saved. Bowties does not detect this; the user guide recommends re-reading every Tower LCC+Q after updating.

## 2026-12-24 extension: One codec turns config bytes into values

**Problem.** After the memory-image hand-off, three decoders still turned the same bytes into values. The config tree and the Sync Panel each read text as Latin-1, while the encoder wrote UTF-8, so "Zürich" showed as "ZÃ¼rich" and an edit wrote the garbled text to the board. The copies also differed for 2-byte floats, which the Sync Panel could not read.

**Decision.** `bowties_core::field_codec` is the only conversion between raw field bytes and `ConfigValue`, for every leaf type and in both directions. Text is NUL-terminated UTF-8. Malformed input decodes to U+FFFD, as OpenLCB_Java `ConfigRepresentation.StringEntry` does (ADR-0019). Two differences from JMRI are deliberate: 0xFF bytes are dropped, because erased flash should read as empty, and text that is too long is cut between characters rather than mid-character.

**Rejected.**

- Correcting the two Latin-1 decoders in place: leaves copies of the rule that must be kept equal by hand.
- Sharing only the text rule: number decoding stays duplicated, and it had already drifted.
- Reading invalid UTF-8 as Latin-1: differs from JMRI, and garbles a whole field when only its last character was cut.
- Repairing garbled saved layouts on open: a guess that could hide text that really is garbled on the board.

**Consequence.** Layouts saved by 0.4.2 or earlier keep garbled text until the board is re-read and the layout saved. Editing garbled text before that still writes it. The user guide covers both.

## 2026-12-24 extension: 2-byte floats round correctly, unlike JMRI

**Problem.** `field_codec` rounded the mantissa of a 2-byte float separately from its exponent and dropped the carry. 1.9999 was written as 1.0, and values from 65520 up to 65536 as 32768. Decoding doubled every subnormal (below 2^-14).

**Decision.** Encoding gives the nearest 2-byte value: rounding up carries into the exponent, and 65520 and above become infinity. Ties round away from zero, as in JMRI; S-9.7.4.1 names no rounding mode. OpenLCB_Java `Float16` drops the same carry and mishandles subnormals. We do not copy that, because it stores a different number from the one the user typed (ADR-0019 does not ask us to copy defects).

**Rejected.** The `half` crate: a new dependency for two small functions.

**Protected by.** `field_codec` unit tests, including one that decodes and re-encodes all 65,536 bit patterns.

## 2026-12-24 extension: CDI addresses are worked out in one place

**Problem.** Five walkers each derived field addresses from CDI offsets, sizes and replication, and they disagreed. Config reads counted every float as 4 bytes, although the CDI allows 2, 4 or 8. Reads and the Sync Panel counted every action as 1 byte. After such an element, the read plan missed bytes the config tree then asked for, so fields had no value although the read was complete. The Sync Panel could resolve a field's address to a different field, and write with that field's type and length.

**Decision.** `lcc_rs::cdi::place_elements`, with `Group::instance_addresses` and `Group::instance_count`, is the only code that derives CDI addresses and sizes. The config tree, the read plan, the Sync Panel lookup and the card commands all use it. The rule is S-9.7.4.1's, and any CDI consumer needs it, so it lives in `lcc-rs`. OpenLCB_Java `ConfigRepresentation` also places every element in one traversal (ADR-0019).

**Rejected.**

- Correcting the wrong sizes in place: leaves five copies to keep equal by hand.
- Sharing only a size helper: offset and stride arithmetic stays duplicated.
- Using the config tree as the only address map: `lcc-rs` group strides would remain a second size rule.

**Protected by.** Placement tests in `lcc-rs`, and a test that the read plan and the config tree agree on every field's space, address and size.

## 2026-12-24 extension: Unknown CDI elements keep their space

**Problem.** The parser dropped tags it did not know. S-9.7.4.1 lets a later minor version add data elements, and says an unknown tag with a `size` inside a segment or group still occupies its `offset` plus `size` bytes. On a board using one, every later field in the segment would be read from, and written to, the wrong address.

**Decision.** The parser keeps such a tag as `DataElement::Unknown`, and `place_elements` counts it like any other element. It is never read or written. The configuration view shows a read-only row saying this version of Bowties does not support it, as TN-9.7.4.1 section 2.6 advises and OpenLCB_Java `CdiPanel` does (ADR-0019). An unknown tag without a usable `size` is ignored. This differs from OpenLCB_Java, which still applies its `offset`: the standard reserves space only when `size` is present.

**Rejected.**

- Keeping the space without showing anything: the user would not learn that a setting is missing.
- Treating the tag as a blob: right address, but it labels the element as something it is not.

**Protected by.** Parser placement tests in `lcc-rs`, tests that the config tree, read plan and Sync Panel lookup agree around an unknown element, and a `TreeLeafRow` test for the notice.

## 2026-12-24 extension: Delayed write replies are decoded and matched

**Problem.** A board may acknowledge a write with Reply Pending and send the result later, in a Write Reply datagram. The write exchange read the error code from the address bytes, so a read-only refusal (0x1083) arrived as code 0. It looked at one frame, although a reply for a space outside 0xFD-0xFF, or one with a message, takes several. It also took any memory-configuration datagram without the error bit as success, so a late read reply could report a write as done.

**Decision.** `MemoryConfigCmd::parse_write_reply` is the only decoder of write replies (S-9.7.4.2 section 4.9; OpenLCB_Java `MemoryConfigurationService` reads the same offsets). The exchange reassembles the datagram and acknowledges it once. It accepts success or failure only from a write reply for the address and space it wrote. Anything else is acknowledged and discarded, and the exchange keeps waiting, as it already does for reads.

**Difference from JMRI (ADR-0019).** On a mismatched reply JMRI sends the request again, up to 3 tries. We do not, because that can leave two replies outstanding for one write.

**Legacy path removed.** The S4 extension above kept `LccConnection::write_memory`. Nothing called it, it had the same fault, and one of its tests asserted the wrong layout. It is deleted; `PeerSessionHandle::write_memory` is the only write.

**Rejected.**

- Correcting only the byte offsets: replies of several frames and replies to other requests stay wrong.
- One shared reply check for reads, CDI downloads and writes: it would change how the other two exchanges behave, and they differ on purpose.

**Not covered here.** Reads and CDI downloads checked the address of a successful reply, but not of a failed one. The 2026-12-25 extension closes this.

**Protected by.** Codec tests in `memory_config.rs` and delayed-reply tests in `lcc-rs/tests/peer_session_config.rs`.

## 2026-12-25 extension: Read replies are matched before their result is used

**Problem.** The 2026-07-14 reply check compared the address of successful replies only, in one copy for CDI downloads and one for memory reads. A late failure from an earlier request ended the current one; a late 0x1082 (address out of bounds) ended a CDI download early. Neither copy compared the address space, so a late success from another space at the same address was accepted as data. A late write reply, or any other datagram, failed the exchange and sent `TerminateDueToError`.

A reply can arrive late after a timeout, a cancel or a resent request. A session does not read its inbound channel while idle (ADR-0016), so such a reply goes to the next exchange, however much later that starts.

**Decision.** `MemoryConfigCmd::match_read_reply` is the only rule for whether a datagram answers a read. It takes the requested space and address, and returns a success or failure only for a reply that names both. `on_cdi_frame` and `on_memory_read_frame` use it, and each keeps its own handling of the result: 0x1082 ends a CDI download cleanly and fails a memory read. Anything else is acknowledged and discarded, and the exchange keeps waiting. A read reply that cannot be parsed still fails the exchange.

**JMRI alignment (ADR-0019).** OpenLCB_Java `MemoryConfigurationService` compares address and space before it looks at the failure bit. On a mismatch it resends; we keep waiting, for the reason given in the write-reply extension above.

**Consequence.** A board whose failed reply names an address or space other than the requested one now causes a timeout. S-9.7.4.2 section 4.5 defines the field as the starting address, and no such board is known.

**Rejected.**

- Adding the missing checks to each result branch: keeps two copies of the rule, and other datagrams stay fatal.
- Accepting 0x1082 at any address: keeps the early end of a CDI download.
- Discarding inbound frames while idle: does not cover queued requests or resends.

**Not covered.** Datagram Received OK, Datagram Rejected and Optional Interaction Rejected carry no address or space, so a late one can still affect the next exchange.

**Protected by.** Matcher tests in `memory_config.rs` and late-reply tests in `lcc-rs/tests/peer_session_config.rs` and `lcc-rs/tests/peer_session_cdi.rs`.
