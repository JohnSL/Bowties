---
name: to-proposal
description: Write up the current conversation, usually a grill-with-docs session, as a feature proposal to use as input to /speckit.specify. Synthesizes what was already discussed; does not interview. Use when user says "to-proposal", "write the proposal", or wants to turn a grilling session into a proposal.
---

# To Proposal

Turn what this conversation settled into a feature proposal: the input to `/speckit.specify`. Runs after `/grill-with-docs`, in the same conversation.

**Do not interview the user.** Write up what you have. Anything unsettled goes in the proposal as *Open*, not to the user as a question.

If the conversation holds no feature discussion, stop and suggest `/grill-with-docs`. If earlier parts were summarized and you can't tell exactly what the user decided on a point, mark it *Open* rather than reconstructing it.

## Process

### 1. Collect the decisions

List every decision, constraint, rejected alternative and open item from the conversation. Later answers replace earlier ones. Give each a status:

| Status | Use only when |
|---|---|
| *Decided* | The user stated it or explicitly accepted your recommendation |
| *Recommended* | You proposed it and the user has not answered |
| *Open* | It is unsettled, or needs a bench test, trace or mockup |

Silence is not agreement. Never upgrade a recommendation to *Decided*.

Keep precise answers precise: numbers, ordering, "never" and "only when" rules, and exact UI wording go in as agreed.

### 2. Look for gaps

Check which of these matter to the feature and were never discussed:

- offline, placeholder and not-yet-read nodes
- unsaved edits, and saved Pending Changes not yet written
- another operation already running on the same node (read, write, discovery)
- disconnect, timeout, cancel and partial results
- node or Bowties restart, and bus power loss
- a CDI or firmware version that changed
- changes made by another tool, such as JMRI
- resources or events shared with another facility, channel or bowtie
- layouts saved by earlier versions
- undo, edit and removal after setup

Add each relevant gap as *Open*, with a suggested answer. Leave out the ones that don't apply.

### 3. Write the file

Write to `specs/proposals/<slug>-proposal.md`, unless the user names another path. If a proposal for this feature already exists, read it and update it in place, keeping content this conversation did not change.

Use the structure in [PROPOSAL-FORMAT.md](PROPOSAL-FORMAT.md). Use the terms in `product/glossary.md`.

Link to glossary and ADR changes made during the session instead of repeating them. List any that were agreed but not made. Do not edit the glossary, ADRs, backlog or issues from this skill.

### 4. Check for lost decisions

Go back through the list from step 1 and confirm that each item is in the file with the same meaning and status. Fix anything missing or softened.

### 5. Report

Give the user:

1. The path of the proposal.
2. Each decision in a few words, with the section it landed in, so they can check it against their memory.
3. The *Recommended* and *Open* items. Point out any that could change the scope, and suggest returning to `/grill-with-docs` for those.
4. The next step: `/speckit.specify` with the proposal's path. Mention that it creates the feature branch and that uncommitted files, including glossary and ADR edits from the session, move to that branch. They should not be committed to `main` first.

Do not commit, create a branch, or run `/speckit.specify`.
