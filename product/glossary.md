# Bowties Glossary

Domain vocabulary for humans and AI agents working in the Bowties codebase. Canonical terms are **bolded**; alternatives to avoid are listed under _Avoid_.

## Protocol

**LCC**:
Layout Command Control — the NMRA standard (S-9.7) for decentralized node-to-node communication over model railroad layouts.
_Avoid_: OpenLCB protocol (LCC is the standard; OpenLCB is the reference implementation)

**OpenLCB**:
The reference implementation specification for the LCC standard, defining message formats, timing, and state machines.
_Avoid_: "the LCC standard" (OpenLCB implements the standard), "a protocol" (it is a specification family)

**CAN**:
Controller Area Network — the physical and link-layer transport used by LCC, delivering 8-byte frames over a bus topology.
_Avoid_: "the protocol" (CAN is transport, not the protocol), "LCC" (conflating layers)

**Node**:
A discrete LCC device on the network with a unique 6-byte Node ID that participates in message exchange.
_Avoid_: device, module, endpoint

**Node ID**:
A globally unique 6-byte (48-bit) identifier assigned to a node at manufacture, displayed in dotted-hex format `05.02.01.02.00.FF` and normalized to canonical form for comparison.
_Avoid_: address (that is the alias), serial number

**Node Alias**:
A dynamically allocated 12-bit temporary address assigned during CAN startup, used in frame headers to reduce bandwidth.
_Avoid_: address (alone), Node ID (permanent vs dynamic), short ID

**Event ID**:
An 8-byte (64-bit) unique identifier used by producers and consumers to communicate without direct knowledge of each other. Stored and compared in canonical contiguous hex form (`0201570002D90100`); displayed to users in dotted-hex form (`02.01.57.00.02.D9.01.00`). See ADR-0010.
_Avoid_: message ID, signal ID, event code

**Producer**:
A node or element that creates and transmits an Event ID onto the network.
_Avoid_: sender, publisher, transmitter

**Consumer**:
A node or element that listens for and responds to an Event ID transmitted by producers.
_Avoid_: receiver, subscriber, responder

**CDI**:
Configuration Description Information — XML metadata from a node describing its memory layout, configuration fields, and semantic meaning of each byte range.
_Avoid_: CDI data, config schema, memory map

**SNIP**:
Simple Node Information Protocol — a datagram-based query/response that retrieves human-readable metadata from a node (manufacturer, model, user name, versions).
_Avoid_: node info, discovery protocol (discovery queries presence; SNIP queries metadata)

**PIP**:
Protocol Identification Protocol — a query/response that returns a node's capability flags indicating which LCC features it implements.
_Avoid_: protocol version, feature flags

**MTI**:
Message Type Indicator — a field in the CAN frame header that identifies the type and direction of an LCC message.
_Avoid_: message type (alone), message code, frame type

**Datagram**:
A multi-frame LCC protocol unit (1–72 bytes across 1–10 CAN frames) with integrity checking, used for config reads, SNIP, and other transfers exceeding 8 bytes.
_Avoid_: message (single-frame), packet, stream (streams are a separate LCC protocol)

## App Model

**Bowtie**:
A card representing one logical connection (one shared Event ID) linking one or more producers to one or more consumers, shown with producers on the left and consumers on the right.
_Avoid_: connection (vague), event (UI representation, not the protocol event), link

**Connector**:
A modular physical slot or daughterboard interface on a carrier board, managed via `connectorSlots` and `daughterboardReferences` in the node profile.
_Avoid_: slot (connectors are physical; slots are CDI config areas), port, interface

**Pill**:
A searchable dropdown component (`PillSelector`) rendered as a compact pill button that opens a selectable list and closes when a selection is made or another pill opens.
_Avoid_: dropdown, selector, autocomplete (PillSelector has dedicated mutual-exclusion behavior)

**Connection Element**:
A node/element pair (node display name + CDI path) that participates in a bowtie as either a producer or consumer.
_Avoid_: event slot (the field holding the event ID), element (ambiguous alone), role (the element has a role)

**Display Name**:
The human-readable label shown for a node in the UI, resolved via the Display Name Fallback chain.
_Avoid_: node name, label, friendly name

**Display Name Fallback**:
The priority-ordered resolution rule: user_name → manufacturer+model → model → Node ID hex.
_Avoid_: name resolution, fallback chain (imprecise)

**Layout**:
A persistently saved YAML file containing the node tree, offline changes, sync session state, bowtie metadata, and connector selections for a particular LCC layout.
_Avoid_: config file, session, project, template

**NodeKey**:
A unified identifier for nodes in the Bowties backend and frontend. On the frontend it is a branded discriminated union (`LiveNodeKey | PlaceholderNodeKey`) defined in `app/src/lib/utils/nodeKey.ts`; on the backend and on the wire it is the canonical `String` form. Live nodes use their canonical 12-hex `NodeID` (e.g. `"050101011402"`). Placeholder nodes use `"placeholder:<uuidv4>"`. The Proxy Registry, layout layer, and offline-change layer are keyed by `NodeKey`. See ADR-0008 and ADR-0010.
_Avoid_: node_id (ambiguous — could mean the 6-byte LCC Node ID or the string key), node identifier, BrandedNodeKey (renamed to NodeKey 2024-12)

**Placeholder (Board)**:
A node that exists only in the Bowties layout, not on the physical LCC bus. Represented as a `NodeSnapshot` with `node_id: None` and `profile_stem: Some(...)`. In memory, a `SynthesizedNodeProxy` in the Proxy Registry. The placeholder factory (`placeholder.rs`) synthesizes what bus discovery would have produced. All event ID fields are pre-filled with `[0u8; 8]` (all-zero, excluded from bowtie binding by the zero-prefix rule). See ADR-0009.
_Avoid_: virtual node (implies protocol presence), stub, mock

**Information Channel** (a.k.a. **Channel**):
A typed, named representation of a single piece of layout-meaningful information (e.g., "Block 7 Occupancy", "Block 5 Indicator LED") independent of protocol details. Channels are the foundational binding entity for railroad-level abstractions — facilities bind channels by **Role**, not pins. Persisted in `channels.yaml`. Key attributes: stable ID (UUID v4), user-assigned name, **Role**, **Style**, **Ownership**, **Binding**. See Spec 015 (original shape) and Spec 018 (role/style/ownership extension). Every channel is bound to specific hardware; channels without a binding are not a persistable state.
_Avoid_: sensor (protocol-specific), input (hardware-level), event (protocol-level), "logical channel" (channels always have a binding), "resource" (Style is the implementation-shape concept)

**Channel Type** _(retired by Spec 018; superseded by **Role**)_:
Pre-018 classification on a channel. Replaced by the **Role** + **Style** pair: Role replaces the state-vocabulary part; Style replaces the hardware-shape part. Removed from the persistent schema in the final implementation slice of Spec 018.
_Avoid_: using `channelType` in new code or new specs — say **Role** for state vocabulary and **Style** for hardware shape.

**Hardware Reference** _(extended by Spec 018; renamed to **Binding**)_:
The backing physical source for a channel. Pre-018: `{ nodeKey, connector, input }`. Post-018: a discriminated `Binding` shape — `{ kind: 'connectorInput', nodeKey, connector, input }` for BOD-style inputs, `{ kind: 'lampRow', nodeKey, rowOrdinal }` for Direct Lamp Control rows, with the discriminator chosen by the channel's **Style**. Displayed via `resolveNodeName(nodeKey)` — never the raw key.
_Avoid_: source, origin, pin reference, `hardwareRef` (in new code, use `binding`)

**PCER (Producer/Consumer Event Report)**:
An LCC message (MTI 0x195B4) carrying an 8-byte Event ID, broadcast on the bus when a producer fires. Every node on the bus receives every PCER. This is the primary mechanism for real-time state communication (e.g., a BOD board sending "block occupied").
_Avoid_: event message (too vague), notification

**Event State Store**:
A session-scoped, transient frontend store that records every PCER event received from the LCC bus. Maintains a map from Event ID (hex) to last-seen timestamp. Channel-unaware — records all events regardless of whether they match a known channel. Channel state is derived at display time by joining the event ledger with resolved event IDs. See Spec 016.
_Avoid_: event log (implies persistence), event monitor (that's a future UI), subscription store

**Event Mapping**:
Profile-declared mapping from a channel type's abstract states (e.g., occupied/clear) to specific CDI producer event leaf indices within the channel's hardware scope. Part of the `channelInputs` section in daughter board metadata. This is how the system knows which configured event ID means "occupied" vs "clear" for a given board model.
_Avoid_: event binding, event wiring (that's bowtie creation)

**Railroad Tab**:
The third (rightmost) tab in the main application view. Hosts the **Channels Panel** (hardware-organised list of every channel in the layout) and the **Facilities Section** (named instances of behavior templates; an **Automatic Block Signals** card draws a read-only **Track Diagram** with live occupancy). The home for layout-level railroad abstractions.
_Avoid_: channel tab, inventory tab, layout tab (overloaded with "layout file")

**Channels Panel**:
The hardware-organised list of every channel in the layout, rendered in the **Railroad Tab**. Grouped by node + subsystem (not by **Channel Type**). Each row shows ownership, role, style, identity (the pin(s) claimed), name, live state, and the slot/facility currently bound to it (or "unbound"). Functions standalone — hardware verification needs no facility. See Spec 018 (FR-031).
_Avoid_: channel inventory (pre-018 surface, retired), channel list, hardware panel

## Facilities System

**Facility**:
A named, persisted instance of a **Behavior Template**, carrying intent and typed channel membership in `facilities.yaml`. Current kinds are **Automatic Block Signals** (ordered blocks and signals) and **Panel** (ordered entries and "lit when"). Their **Claimed Resource**s and status are derived from the record, slots and effective configuration. Their effects are ordinary configuration edits and **Pending Change**s that ride Save (ADR-0001); facilities add no separate sync/deployment machinery. Block Indicator is a retired kind accepted only during automatic load conversion to Panel, preserving its existing event connections.
_Avoid_: arrangement, signal, device, behavior, automation (these describe future template families; "facility" is the generic noun)

**Panel**:
A **Facility** for one physical panel or fascia (Spec 021). It holds an ordered list of block entries; each entry references a detected block and may have one lamp, a lamp-indicator **Channel** on a Signal LCC Direct Lamp Control row in the facility's `lamps` slot. The lamp lights when its block is occupied (or clear, by the panel's "lit when" setting or a per-entry override). The pin a lamp drives is its row's Lamp Selection. A panel composes into ordinary configuration edits that Save writes; it creates no bowties. Status: Empty, Incomplete (an entry needs a lamp), or Wired. Replaces Block Indicator.
_Avoid_: indicator panel, mimic (as a type name), Block Indicator (for the new facility)

**Behavior Template**:
A declared template for a **Facility** with a stable ID, display name and typed slot declarations. The registered Panel and Automatic Block Signals templates compile their intent into configuration edits and have empty bowtie state mappings. The retired Block Indicator mapping (`occupied → lit`, `clear → unlit`) survives as the conversion default, not a runtime composer. Registry: `bowties-core/src/behavior_templates.rs`.
_Avoid_: template (alone — ambiguous with structure profile), scenario, recipe (recipes are profile-level), preset

**Facility Slot**:
A named position within a **Facility**, carrying a producer/consumer designation, a required **Role**, and an optional bound **Channel** reference. Empty slots are first-class — they are how an incomplete plan is represented. A channel is bound to at most one facility slot. A facility record may also reference a channel without binding it (a Panel entry's block, an Automatic Block Signals block); such references are not slot bindings. Distinct from **CDI Slot** / CDI group (which is a config structure, not a binding).
_Avoid_: "slot" alone (qualify as "facility slot" or "CDI slot"), placeholder, hole

**Role** (Channel Role):
What a **Channel** does in the layout — its state vocabulary plus the slot-binding contract. A **Facility Slot** binds by role. Examples: `block-occupancy` (states `unknown` / `occupied` / `clear`); `lamp-indicator` (states `unknown` / `lit` / `unlit`); future `signal-aspect-3-color`. Every role includes `unknown` as a first-class state for "no observation yet". State values name real-world intent, never electrical or boolean abstractions (`true`/`false`, `on`/`off`). Roles are declared in Rust code (typed enums for exhaustive match safety); state-vocabulary changes are a code change, not a YAML change. Internally a role corresponds to an interface in the OO sense; user-facing language is always "role".
_Avoid_: channel type (pre-018 term, retired), kind, classification, role (in another sense — e.g., "event role" is a separate Spec 014 concept; qualify when both are in scope)

**Style** (Channel Style):
The specific hardware-shape realisation of a **Role** — the pins claimed, the producer/consumer event-leaf mapping, the constraint contract over the claimed pins' CDI fields, and whether instances are user-creatable. Multiple styles may realise the same role (e.g., a future `2-led-bicolor-aspect` and `3-led-direct-aspect` both realising a `signal-aspect-3-color` role). Examples: `bod-block-detector-input` (1 input pin → `block-occupancy`, auto-created by BOD daughter-board selection); `single-led-direct-lamp` (1 Direct Lamp Control row → `lamp-indicator`, user-creatable via Add channel). Declared in profile YAML; the in-code registry maps `styleId → realisation`. Internally a style corresponds to an implementation class realising the role's interface; user-facing language is always "style".
_Avoid_: implementation, variant, hardware kind, role-impl, "resource" (Style replaces the older "resource type" framing)

**Channel Ownership**:
The lifecycle classification of a **Channel**, deciding who may destroy it. Two values: `hardware-owned` (auto-created when a hardware-config choice fixes the role of pins — e.g., BOD daughter-board selection — and auto-deleted when that selection is cleared or changed; user rename does not change ownership) and `user-owned` (created via a **Facility Slot**'s *Add channel* action and deleted when removed from its only slot in this slice — no ref-counting yet). When a channel is destroyed, any facility slot bound to it becomes empty; if the facility was **Wired** it returns to **Incomplete**.
_Avoid_: provenance, source, origin, "system channel" / "manual channel" (vague)

**Binding** (Channel Binding):
The discriminated reference from a **Channel** to the specific pin(s) it claims on a specific subsystem on a specific node. Shape: `{ kind: 'connectorInput' | 'lampRow' | …, …style-specific fields }`. The `kind` MUST match the **Style**'s declared binding shape. Replaces the pre-018 `hardwareRef` field; see also that entry.
_Avoid_: hardware reference (pre-018 term), wiring (wiring is the bowtie/bus side), target, anchor. Exception: **Wiring** is the modeler-facing name of the Automatic Block Signals step where signal outputs are chosen, because modelers wire LEDs to those pins. Code and docs still call the result a binding.

**Facility Status**:
The derived lifecycle status of a **Facility**, computed by a pure function over slot fullness — never stored on persistence (ADR-0004). Two values: `Incomplete` (at least one slot empty; no underlying bowtie(s) exist for the template's mapping) and `Wired` (all slots filled; underlying bowtie(s) exist, created via the existing bowtie creation mechanism). Transitions are automatic; there is no separate "deploy" action in Spec 018.
_Avoid_: "Live" (the original Spec 018 draft used this; renamed to **Wired** to distinguish structural completeness from bus-sync state, which the existing layered storage system owns), "state" (Channel has state; Facility has status), "ready" / "complete" (vague)

**Style Constraint Contract**:
A declaration on a **Style** describing how its **Channel**s manage the CDI fields of the pins they claim — fix a field to a specific value, restrict it to a subset of allowed values, or hide it entirely. Unmanaged fields stay freely user-editable. Spec 018 repositions the existing BOD-family `validityRules` (today on daughter-board entries) onto the `bod-block-detector-input` style; the renderer (the existing profile-driven relevance/validity surface) is unchanged. The user cannot put a managed field into a state that would invalidate the channel's semantics.
_Avoid_: validity rules (the renderer mechanism; the contract is the source declaration), restrictions, locks, schema

**Automatic Block Signals**:
A **Facility** (Spec 020) that signals one or more existing detected blocks entered in travel order. Each block, or set of joined blocks, gets one entrance **Signal** per direction signaled (one or both). Its guided steps are Blocks, Aspects, Appearance and Wiring; Done on Wiring saves it (a Review step is deferred). The facility compiles to Signal LCC configuration (mast, Rule to Aspect, conditionals) staged as **Pending Change**s. Code and older specs also call one instance a "Line".
_Avoid_: Signal Line (pre-S2R name), ABS system, signal wizard

**Signal**:
An entrance signal of an **Automatic Block Signals** facility. It has a stable identity, a name, the block it protects, and one `signal-indication` **Channel** for its outputs. It shows an **Aspect** chosen by its own block's occupancy and the next signal's Aspect.
_Avoid_: mast (the Signal LCC CDI structure that realises a signal), head (one lamp group of a signal, not the signal itself)

**Protected Block**:
A detected block a **Signal** watches: the block it enters plus any blocks joined to it in the facility's block list. Any protected block occupied means the signal shows Stop.
_Avoid_: governed block, signal block (the signal's whole run, which may include protected blocks on another board)

**Run**:
Whether a **Signal** faces traffic moving with its facility's block list or against it. With the **Protected Block**, it identifies the signal. Eastward and westward only say how the list is drawn.
_Avoid_: direction (the drawn eastward or westward), side

**Logic Placement**:
Which Signal LCC Logic conditional slots each Bowties Logic group occupies on one board. A group is a run of consecutive slots ending in `Last (Single)`; one per-board planner keeps placed groups where they are, puts new groups in the lowest free run, and moves the fewest slots when a group must grow (ADR-0020). Moving another facility's group is part of placement, not a separate edit.
_Avoid_: slot allocation, conditional numbering

**Automaton**:
The shared, target-independent description of behavior: named inputs and outputs, stored states, timers and the ordered steps that set them. It holds no board addresses, event IDs or STL. A **Facility** can produce one, and each place that runs it (a Tower LCC+Q today) translates it.
_Avoid_: logic model, logic (the boards' own settings), state machine, behavior model (see **Behavior Template**)

**Logic program**:
The STL text a Tower LCC+Q runs, held in up to 16 **Logic groups**. A Tower Logic group is unrelated to a Signal LCC `Logic` conditional or its **Logic Placement**.
_Avoid_: automaton (the description the program is generated from)

**Section**:
The detected blocks of single track between two sidings, in west-to-east order, coordinated by APB. The first and last are its end blocks.
_Avoid_: Run, signal block

**Held**:
The state of one direction of a **Section** whose signals must show Stop. "Not held" leaves the Automatic Block Signals rules to decide. It is published as the opposite, **permitted**, so that false is the restrictive value.
_Avoid_: locked, blocked

**Release delay**:
How long every block of a **Section** must stay clear before its direction is released.
_Avoid_: timeout, debounce

**Track Diagram**:
The drawing of a facility's blocks in travel order, with joins, turnouts, the entrance and exit ends and each **Signal** at its position. The editor's Blocks, Aspects and Wiring steps draw it interactively; the **Railroad Tab** facility card draws the same diagram read-only, with live occupancy.
_Avoid_: track plan, schematic

**Aspect**:
The meaning a **Signal** conveys to a train: Stop, Approach or Clear in the three-indication policy. Aspects are policy; the lamps lit for each aspect are its **Indication**.
_Avoid_: color, state, rule (a Rule is the Signal LCC CDI entry that selects an aspect)

**Indication**:
The physical appearance that shows an **Aspect**: which lamps are lit, for example red for Stop, red plus green for Approach and green for Clear on a two-driver RG searchlight. Decided by the signal's **Style** and appearance, not by the aspect policy.
_Avoid_: aspect (when lamps are meant), color

**Signal Type**:
What every signal of an **Automatic Block Signals** facility looks like: a searchlight with two or three LEDs, a color light, a position light or a color position light. It decides which **Lamp**s each signal has and the channel's **Style**. One type applies to the whole facility.
_Avoid_: style (the channel's hardware shape), display type

**Lamp**:
One LED, or a row or pair of LEDs wired together, driven from one Signal LCC pin. A signal's lamp is named by the **Aspect** it shows (stop, approach or clear); "Red" or "Horizontal row" is its display name. On a two-LED searchlight, Approach lights both lamps. A **Panel** lamp shows a block instead of an aspect.
_Avoid_: output, pin (the board connection a lamp uses), color (as the lamp's identity)

**Head**:
One group of **Lamp**s on a **Signal** that shows one indication. Every signal has one head today, shown as "Head 1" in Wiring.
_Avoid_: signal (the whole thing), target

**Header**:
One of a Signal LCC's labeled pin groups, H1 to H4, each with green, yellow, red and lunar pins. Picking a header in Wiring places all of a **Head**'s lamps at once; it is a shortcut and is not saved.
_Avoid_: port, connector, row

**Claimed Resource**:
A Signal LCC slot that a facility configured: a mast, Logic conditional or Track Circuit for **Automatic Block Signals**, or a Direct Lamp Control row for a **Panel**. Derived, never stored: from the ABS signals' resources and the recorded Logic placement, and from the lamp channels in a panel's `lamps` slot. Recomposition reuses the same slots; removal resets only claimed slots. A slot that is needed but already in use is a blocking issue, never silently overwritten.
_Avoid_: allocation, reservation, owned resource

**Managed field**:
A configuration field whose value Bowties expects, because a **Facility** produced it (every produced value is fixed) or a **Channel**'s **Style Constraint Contract** fixes or restricts it. For a managed field the **Layout** is authoritative; for every other field the node is. A field the contract only hides is not managed.
_Avoid_: owned field, locked field, protected field

**Mismatch**:
A **Managed field** whose effective value (snapshot, then **Pending Changes**, then drafts) breaks what Bowties expects, including a managed field that no longer exists in the node's CDI. Derived on demand, never stored (ADR-0004), and never a **Facility Status**. Resolved by Restore Bowties' values, by changing the setup, or left as a warning.
_Avoid_: conflict (a **Pending Change** status), drift, violation, error

**Hardware-owned Channel**:
See **Channel Ownership**.

**User-owned Channel**:
See **Channel Ownership**.

## Architecture Roles

**Route**:
A Svelte page component (`+page.svelte`) that composes screens, owns visible page-level state, and wires user actions to orchestrators or stores.
_Avoid_: page, screen, controller, view

**Component**:
A Svelte component that renders state, handles local UI interactions, and emits intent events, delegating multi-step workflows elsewhere.
_Avoid_: view, widget, presenter

**Orchestrator**:
A TypeScript module that owns multi-step async workflows, lifecycle transitions, backend call sequencing, and cross-store coordination.
_Avoid_: service, manager, controller, handler

**Store**:
A Svelte store module that owns durable frontend state, deterministic transitions, and derived values used by routes and components.
_Avoid_: state manager, service, repository

**Util**:
A pure-function module that owns normalization, formatting, comparison, and translation logic reused across multiple layers, with no hidden side effects.
_Avoid_: helper (util is a helper), service (services have state/side effects)

**Transport Actor**:
An internal runtime abstraction that manages the physical CAN/serial connection and dispatches frames to protocol handlers. Its writer is a bounded FIFO that bounds each send with a per-transport `SEND_TIMEOUT` (ADR-0017).
_Avoid_: transport layer, serial handler, connection (Connection owns the Transport Actor)

**Transport Health**:
The wedge-detection contract published by the Transport Actor writer on a `watch` channel (`Healthy` / `Wedged`). A stuck send surfaces as `Wedged` within `SEND_TIMEOUT`, and `TransportHandle::send` fails fast with `TransportUnhealthy` rather than hanging. See ADR-0017.
_Avoid_: connection status (that is a UI-facing app concept), link state

**Node Proxy**:
A per-node actor (thread) that owns all mutable state for a single discovered LCC node (SNIP, PIP, CDI cache, config values, tree snapshots), communicating via message passing through `NodeProxyHandle`.
_Avoid_: node handler, node manager, node service

**Peer Session**:
A per-peer protocol actor in `lcc-rs` that owns every exchange with one remote node (SNIP/PIP queries, CDI download, memory read/write), enforcing single-ACK-owner, single-active-exchange, and per-peer FIFO serialisation. Emits `TerminateDueToError` on our-fault live-wire failures. See ADR-0016 / ADR-0018.
_Avoid_: node session, connection (Peer Session is protocol-layer, per remote node), Node Proxy (that is the app-layer aggregator that delegates to a Peer Session)

**Peer Session Registry**:
The sole spawner of Peer Sessions, keyed by Node ID and gated on identity-carrying inbound frames (VNI / InitializationComplete / AMD). Owns the per-peer inbound demux that routes each frame to its session's bounded channel. Alias renegotiation updates a session in place; it never spawns a duplicate. See ADR-0016.
_Avoid_: session manager, node registry (that is the app-layer `NodeRegistry`), connection pool

## Data & Workflow

**Sync Session**:
A temporary session object that classifies Pending Changes into conflict/clean/already-applied/node-missing rows, presenting unresolved conflicts to the user for apply/skip choices.
_Avoid_: sync state, sync job, sync operation

**Pending Change**:
A configuration or bowtie edit recorded in the layout file that the board has not confirmed. Every Save records configuration drafts as Pending Changes, whether connected or not; a connected Save writes the ones it recorded and reads them back. Each row has a status (pending, conflict, failed, skipped, ...) and, when the board did not take the value, a reason. A row is removed once the board holds the planned value. Stored in `offline-changes.yaml` (legacy file name) alongside the layout file. A Pending Change is not a draft: drafts are unsaved edits that become Pending Changes when saved.
_Avoid_: offline change, modified value, unsaved change, draft, queued change

**Re-read Configuration**:
The user action that reads one online node's whole configuration again, compares it with the layout snapshot, accepts unmanaged changes as unsaved changes, and reports **Mismatches**. A partial read changes nothing. Distinct from View > Refresh Nodes (discovery) and from the first-time **Config Read Session**.
_Avoid_: refresh, sync, reload, reconcile (as the action name)

**Config Read Session**:
A multi-step orchestrated process that sequentially reads CDI and PIP from each discovered node, updates the node tree, and signals completion.
_Avoid_: config read (alone), CDI read (CDI read is one step), configuration sync

**Layout value**:
The value a configuration field should have according to the open layout: the planned value of its waiting **Pending Change** if there is one, otherwise its saved value.
_Avoid_: expected value (that is a **Managed field**'s rule)

**Difference**:
A field whose value on the board is not its **Layout value**. A value the board already stores as closely as it can (a rounded decimal, text cut to fit) is not a difference.
_Avoid_: conflict (a **Pending Change** status), mismatch (a **Managed field** that breaks its rule)

**Live value**:
A value a board only reports, such as Track Voltage. A **Profile** marks the field as not part of the layout, so Bowties shows the value after reading the board but never saves or compares it. It is gone after a disconnect.
_Avoid_: read-only value (a read-only field can still be part of the layout)

## Profile System

**Profile**:
A set of structured YAML/JSON files extracted from a node's CDI XML and PDF manual, enabling guided configuration workflows.
_Avoid_: node profile (redundant), configuration template, metadata file

**Structure Profile**:
The graduated `.profile.yaml` file shipped with the app and maintained as the durable runtime source for a specific node model. It contains event roles, relevance rules, connector definitions, field access (which fields are read-only, and which are not part of the layout), and optional presentation metadata. Presentation metadata may target an exact integer leaf or an eligible non-replicated group; group presentation applies only to immediate integer-leaf children.
_Avoid_: extraction profile (that is the full 7-file authoring set)

**Relevance Rules**:
Configuration conditions identifying when certain CDI sections become irrelevant based on other field values (e.g., "consumer events irrelevant when Output Function = No Function").
_Avoid_: visibility rules, conditional rules, dependency rules

**Cascade Rules**:
Configuration repairs staged by the profile system when connector selections invalidate current field values, automatically written as part of sync apply.
_Avoid_: repair rules, auto-fix, side-effect rules

**Guided Configuration**:
A UI/workflow mode that uses profile relevance rules and field descriptions to present only applicable configuration sections and step-by-step recipes to users.
_Avoid_: assisted configuration, wizard (implies linear flow; guided is contextual), smart forms

**Fully Captured**:
A node whose CDI tree has been read into `nodeTreeStore` *and* is not currently in `partialCaptureNodesStore`. The threshold from ADR-0007 — the *tree-completeness* half of persistability. A fully-captured node is not yet persistable on its own; live nodes additionally require **Config Read**.
_Avoid_: "complete" (ambiguous), "captured" alone (drops the partial-capture exclusion)

**Config Read**:
Membership in `configReadNodesStore` — the user has run "Read all configuration" against the node and real values are in hand. Distinct from "the CDI tree is loaded" (that is **Fully Captured**). For placeholders this concept does not apply: a placeholder is persistable as soon as it exists.
_Avoid_: "values loaded", "fetched" (both ambiguous with CDI fetch)

**Persistable in Layout (`isPersistableInLayout`)**:
The single predicate governing whether a node can be promoted into the saved layout file: `isFullyCaptured(key) ∧ (isConfigRead(key) ∨ key.kind === 'placeholder')`. Owned by `effectiveNodeStore` (ADR-0011). Save, the orange in-memory-changes dot, the unsaved-changes count, and the unsaved-new sidebar badge all derive from this one predicate so they cannot drift.
_Avoid_: "saveable", "dirty" (a layout can be dirty without any persistable in-memory node — e.g. a metadata edit), "promotable" (used historically; superseded)

**effectiveNodeStore**:
The per-node layout facade (ADR-0011, sibling to `effectiveLayoutStore`). Projects `nodeTreeStore`, `nodeInfoStore`, `configReadNodesStore`, `partialCaptureNodesStore`, `layoutStore.activeContext`, and the edit-layer stores into `nodeOrigin`, `isFullyCaptured`, `isConfigRead`, `isPersistableInLayout`, `unsavedInMemoryNodeIds`, `unsavedRemovedNodeIds`, `isDirty`. Reads only — never writes through. Lives at `app/src/lib/layout/effectiveNodeStore.svelte.ts`, exposed via `$lib/layout`.
_Avoid_: "node store" (overloaded), "dirty store"

## Relationships

- A **Node** has exactly one **Node ID** (permanent) and one **Node Alias** (per session, dynamic)
- A **Node** may have zero or one **SNIP** data set (some nodes don't support SNIP)
- One **Event ID** maps to one **Bowtie**; a **Bowtie** defines producers + consumers for that Event ID
- A **Bowtie** has one or more **Connection Elements** as producers and one or more as consumers
- A **Layout** contains one **Node Tree** with one **Node Proxy** per discovered node
- A **Node Proxy** (app-layer) delegates every protocol exchange to at most one **Peer Session** (protocol-layer) for the same node, fetched per-call from the **Peer Session Registry**
- The **Peer Session Registry** owns exactly one **Peer Session** per remote **Node ID**; **Node Alias** renegotiation updates that session in place rather than spawning a duplicate
- A **Profile** is specific to one node model; it may contain **Relevance Rules** and **Cascade Rules**
- **Relevance Rules** govern CDI sections (many-to-many: one rule may affect multiple sections; one section may be governed by multiple rules)
- A **Sync Session** classifies **Pending Changes** into actionable rows
- An **Information Channel** has exactly one **Binding** linking it to pin(s) on a subsystem on a node (replaces the pre-018 **Hardware Reference**)
- An **Information Channel** has exactly one **Role** (state vocabulary + slot-binding contract) and exactly one **Style** (hardware-shape realisation); every channel's Style realises its Role
- An **Information Channel** has exactly one **Channel Ownership** (`hardware-owned` or `user-owned`) deciding its lifecycle
- A **Layout** contains zero or more **Information Channels** (persisted in `channels.yaml`)
- A **Layout** contains zero or more **Facilities** (persisted in `facilities.yaml`)
- A **Facility** has exactly one **Behavior Template** and one **Facility Slot** per template-declared slot
- A **Facility Slot** is either empty or bound to exactly one **Channel** whose **Role** matches the slot's required role
- A **Channel** is bound to at most one **Facility Slot** at a time (Spec 018; ref-counting + fan-out are Future Considerations)
- A **Facility** has exactly one derived **Facility Status** (`Incomplete` or `Wired`) computed from its slot fullness; status is never persisted (ADR-0004)
- A **Style** has exactly one **Style Constraint Contract** governing its claimed pins' CDI fields
- A **Managed field** has one or more expectations, each owned by one **Facility** or one **Channel**; a **Mismatch** is one failed expectation

## Flagged Ambiguities

- **"Element"** is used for (a) Connection Element (bowtie producer/consumer), (b) CDI DataElement (leaf config field), and (c) abstract "node/element pair". Qualify on first use: "Connection Element" for (a), "Config Element" or "CDI Element" for (b).
- **"Display Name"** vs "friendly name": Display Name is canonical. Retire "friendly name" in code comments and docs.
- **"Offline Change" and "Modified Value"** are retired (Spec 020 E3b): both are now **Pending Changes**, recorded by every Save whether connected or not. The file keeps its legacy name `offline-changes.yaml`.
- **"Config Read"** is vague — refers to (a) reading CDI from one node, (b) reading PIP flags, (c) entire multi-node session. Use "Config Read Session" for (c), "read CDI" for (a), "read PIP" for (b).
- **"Profile" scope**: "Structure Profile" = `.profile.yaml` shipped with app. "Extraction Profile" = full 7-file set from manual authoring. Ship only structure profiles.
- **"Cascade Rules"** are defined in specs but not yet fully implemented. Reserve term until implementation lands.
- **Node ID forms**: Both `05.02.01.02.FF.01` (dotted) and `050201020000FF` (canonical) exist. Display and store as dotted; normalize to canonical before comparison. See `product/architecture/naming-and-normalization.md`.
