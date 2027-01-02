# Proposal Format

The reader is whoever writes the spec next, with no access to the conversation. Aim for a document the user can review in one sitting: past proposals run about 1,500 to 3,000 words, and a small feature should be shorter.

## Template

```md
# {Feature Name}: Feature Proposal

Status: **proposed input for `/speckit.specify`** ({date}).
Items marked *Decided* came from the user. *Recommended* items were proposed but not confirmed.
*Open* items are listed under [Open Questions](#open-questions).

## Problem

What the modeler can't do or gets wrong today, and why it matters.

## Outcome

What the modeler can do afterward, in a short paragraph.

## Scope

### In scope
### Out of scope

## Behavior

The feature from the modeler's point of view, in subsections named for what they do or see.
Mark each heading or rule *Decided* or *Recommended*.

## Failure and Edge Cases

What happens when things go wrong or overlap with other work.

## Key Decisions

Each choice that had real alternatives: what was chosen, what was rejected, and why.

## Success Measures

Observable results that show the feature works, including on a real layout where that matters.

## Open Questions

Numbered. Each has a suggested answer, or the test or mockup needed to settle it.

## Evidence

Bench results, traces and documentation, with dates and hardware or firmware versions.
Separate what was observed from what was inferred, and list what is not yet tested.

## Glossary and ADR Changes

Links to changes already made, then changes agreed but not made.

## Notes for Planning

Code-level starting points, constraints and risks. These are not decisions.
```

## Rules

- **Required:** Problem, Outcome, Scope, Behavior, Success Measures, Open Questions. Leave out other sections that would be empty. If nothing is open, say so under Open Questions.
- **Keep implementation in Notes for Planning.** `/speckit.specify` writes a spec without implementation details, and `/speckit.plan` needs these notes later. If the user decided a technical point, still mark it *Decided* there.
- **Out of scope is explicit.** Name the things a reader might assume are included, and say which are later work.
- **Add sections when the feature needs them**, such as a state table or delivery stages.

## Examples

- [Node configuration re-read](../../../specs/022-node-config-reread/proposal.md): behavior and decision labels
- [Live block and signal state](../../../specs/025-live-block-signal-state/live-block-and-signal-state-proposal.md): evidence, and planning notes kept separate
