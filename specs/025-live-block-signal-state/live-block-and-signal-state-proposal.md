# Live Block and Signal State: Feature Proposal

Status: **input to [spec.md](spec.md)** (proposed 2026-12-26).
Start after: Spec 024 (three-pin signal types and both directions) is merged.

## Purpose

When Bowties connects to a running layout, show the current state of every known
block and signal straight away, and keep it current:

1. **Blocks**: occupied or clear, without waiting for a train to move.
2. **Signals**: the aspect each Automatic Block Signals signal is showing.

This proposal covers user behavior and feature boundaries. Bench evidence and
technical notes for planning are at the end.

## User Problem

After connecting, every block shows "Occupancy unavailable" until its detector
reports a change. A block where a train is standing can stay that way for a whole
session. The modeler can't tell a quiet detector from a broken one, and has to move
trains to find out what Bowties could have asked.

Signal aspects are not shown at all. A modeler who has just configured signals must
look at each physical signal and work out whether it is right. The track diagram has
the blocks and signals in place but shows only half of the picture.

The boards already know the answers and give them when asked.

## Proposed Capability

### Story 1: See block occupancy on connect (P1)

The modeler connects with trains standing on the layout. Without anything moving,
each block shows Occupied or Clear everywhere Bowties shows occupancy today: the
Channels panel, the Panel card, and the Automatic Block Signals editor and card.

This story is useful on its own and should be deliverable first.

- Blocks are filled in shortly after their detector board is found.
- A board that joins or restarts later is filled in then, without reconnecting.
- Later changes update the display as they do today.
- A block whose board does not answer, or answers that it does not know, stays
  unavailable. Bowties never guesses.
- Disconnecting clears all live state. Reconnecting asks again.

### Story 2: See signal aspects on the track diagram (P2)

The modeler opens the Railroad tab and sees, on each Automatic Block Signals card,
the aspect every signal is showing beside the occupancy of every block. As a train
moves, both change together.

- Each signal shows Stop, Approach, Clear or unavailable.
- Aspects appear on connect and follow changes, under the same rules as Story 1.
- All signal types and both directions from Spec 024 are covered.
- Color is not the only cue. The aspect name is available as text, including to a
  screen reader.
- The diagram stays readable with eight signals over four blocks.

### Story 3: Know when a reading can't be trusted (P2)

A signal's configuration in Bowties can differ from what its board is running, for
example after edits that have not been saved or written.

- When Bowties can't match a board's report to the signal's current configuration, it
  shows the aspect as unavailable rather than a wrong one.
- The modeler can find out why a block or signal is unavailable, such as offline,
  board not found, no answer, or changes not yet written.

## What an Aspect Reading Means

It is the aspect the board has **selected**. It does not prove that the lamps are
lit, wired to the right pins or the right color. Wording in the app and user guide
must not suggest otherwise, and a reading must never count as verification that the
configuration was written correctly.

## Scope

### In scope

- Every block-occupancy channel whose events Bowties can find in its board's
  configuration.
- Signals that belong to an Automatic Block Signals facility.
- Existing screens only.

### Out of scope

- A view of the whole layout. Bowties would first need a way to describe how blocks,
  turnouts and signal lines connect. This feature supplies the live data for it.
- Signal masts configured outside Bowties.
- Comparing the reported aspect with the one the occupancy calls for.
- Setting an aspect or occupancy from Bowties, or simulating trains.
- Turnout position.
- Reading back and verifying written configuration (Spec 020, E4).
- History or logging of state changes.

## Success Measures

- With trains standing still, all blocks on responding boards show the correct state
  within 2 seconds of their board being found, on a layout with 16 blocks.
- On the two-signal bench layout, displayed aspects match the physical signals for
  every combination of occupied and clear blocks, both after connecting and after a
  train moves.
- Restarting a detector or signal board while connected leaves no stale reading.
- No block or signal is ever shown with a state its board did not report.
- Connecting sends no events that could change the layout.

## Questions for `speckit.clarify`

1. **Unwritten changes**: should a signal with pending changes always show as
   unavailable, or keep showing its aspect while the aspect events still match?
   *Suggested: keep showing it while they match.*
2. **Where aspects appear**: only on the facility card, or also in the editor's
   diagrams and the Channels panel? *Suggested: the card and Channels panel. In the
   editor, a live aspect beside unsaved choices could mislead.*
3. **How an aspect is drawn**: a simple color in the existing signal symbol, or a
   small version of the Spec 024 preview for the chosen signal type? *Suggested: a
   simple symbol with a text label, because position lights don't use color.*
4. **Panel lamps**: should lamp channels (lit or unlit) also be filled in on connect?
   *Suggested: only when they come at no extra cost from a block's events.*

## Evidence

Bench captures from JMRI's LCC monitor on 2026-12-26, using a Tower LCC+Q (v1.15,
detector) and a Signal LCC (rev-C7c). Signal names, blocks and rules come from the
`2026-12-25 ABS 3-LED` test layout. Signal 10 protects B1 and signal 20 protects B2.

| Observation | Result |
|---|---|
| Bowties connects | It sends no event queries, and no board volunteers state |
| Query one detector input's two events | One Valid, one Invalid, from the detector |
| Detector restarts | It announces Valid or Invalid for all 16 inputs, but sends no change events for them |
| Bus power cycles | Signal LCCs query the detector for the blocks they use, then show the right aspects, even when a train moved while the power was off |
| Signal LCC starts up | After its start-up queries, it reports Valid for each mast's current "aspect is set" event and Invalid for that mast's other configured rules |
| Train moves while Bowties is connected | The Signal LCC sends an "aspect is set" event for each new aspect |

Reported state in the captures, which is consistent with the configured rules:

| Occupied block | Signal 10 | Signal 20 |
|---|---|---|
| B1 | Stop | Clear |
| B2 | Approach | Stop |

**Not yet tested**: a direct query of a Signal LCC's "aspect is set" event. The
captures show start-up announcements only. Test this before planning Story 2: in
JMRI's Send Frame window, use *Send Identify Producers* with each mast's events.

## Notes for Planning

These are starting points from reading the code before Spec 024 was merged, not
decisions.

### How state is requested

- LCC has no "state of this block" message. Each state has its own event. Bowties
  sends Identify Producer for each event, and the board answers Valid, Invalid or
  Unknown. A block needs two queries and a three-aspect signal needs three.
- JMRI is the compatibility target (ADR-0019). Its sensors query both events of each
  sensor on connect. By default they act on Valid and ignore Invalid.
- JMRI also queries consumers. Asking only producers is suggested here, because the
  detector or mast is the authority and a consumer can hold a stale value. Record this
  difference from JMRI, as ADR-0019 requires.
- Per-event queries are preferred over asking a board for all its events, because a
  Signal LCC would return many unrelated ones. Bowties already asks boards that way
  after a full configuration read, so listening for Valid replies also picks those up.

### Where it fits today

- `app/src-tauri/src/events/router.rs` forwards only event reports to the frontend.
  Producer Identified replies are ignored.
- `eventStateOrchestrator.ts` resolves each channel's event IDs and owns the live
  event subscription. It is the likely owner of asking once per event per connection.
- `eventState.svelte.ts` records the last time each event was seen. A Valid reply can
  be recorded the same way.
- `channelState.ts` compares exactly two events, so signals need more than two states.
- Signal channels resolve to no events today (`bowties-core/src/channel_events.rs`).
- Each facility signal already records its board and mast. Aspect events and rule names
  are in that mast's Rule to Aspect configuration.
- `TrackDiagram.svelte` draws occupancy on each block and an empty head for each
  signal.

### Risks

- **Start-up readings change.** A Signal LCC may report an aspect before it has asked
  about its blocks, then report another. The latest report must win.
- **Unused rules look like Stop.** Unused rule slots also have the rule name `0-Stop`.
  Match rules by the slots the facility configured, not by name alone.
- **Unknown answers are allowed.** The standard lets a board answer Unknown, so other
  detector boards may not support this.
- **Query volume.** Large layouts should not delay discovery or configuration reads.

## Suggested Delivery Order

1. Block occupancy on connect (Story 1).
2. Signal aspects on the track diagram, with the Story 3 rules (Stories 2 and 3).
