---
name: grill-with-docs
description: Grilling session that challenges your plan against the existing domain model, sharpens terminology, and updates documentation (product/glossary.md, ADRs) inline as decisions crystallise. Use when user wants to stress-test a plan against their project's language and documented decisions.
---

<what-to-do>

Interview me relentlessly about this plan until we reach a shared understanding. Map it as a **design tree**: every decision branches into the decisions that depend on it.

### Work in rounds

The **frontier** is every decision whose prerequisites are already settled: the questions you can ask now without guessing at answers you haven't heard. Ask the whole frontier in one round, then wait for my answers. If a question depends on another question that is still open, save it for a later round.

If I ask for one question at a time, do that instead.

Write each round as a plain chat message in this format:

```
❓ **Q1** - **<question title>**: <question, with choices if useful>

➡️ <your recommended answer, and why>

---

❓ **Q2** - **<question title>**: <question, with choices if useful>

➡️ <your recommended answer, and why>
```

- Number questions continuously across rounds, so "Q7" always means one question.
- Word each question so that "yes" accepts your recommendation.
- After each round, work out the frontier again. If an answer changes an earlier decision, say so and reopen it.

### Facts are your job, decisions are mine

Look up anything the code, `product/`, `aiwiki/`, the ADRs, existing specs or open `kind/idea` issues can answer. Don't ask me for it. When a lookup means reading three or more files, use an `Explore` subagent and work from its summary.

Put every decision to me and wait. Never answer one on my behalf. If talking can't settle a question (it needs a bench test, a trace or a mockup), record it as open and carry on with the branches that don't depend on it.

### Finishing

The session is done when the frontier is empty: every branch visited, every fact looked up, nothing silently assumed. Then summarize the decisions and open items, and ask me to confirm that we have a shared understanding. Do not act on the plan before I confirm.

Most decisions belong in neither the glossary nor an ADR, so they exist only in this conversation. Once I confirm, if this is a new feature without a spec, suggest running `/to-proposal` in this same conversation.

</what-to-do>

<supporting-info>

## Domain awareness

During codebase exploration, also look for existing documentation:

### File structure

Bowties uses a single glossary and ADR directory:

```
/
├── product/
│   ├── glossary.md                   ← domain vocabulary
│   └── architecture/
│       └── adr/                      ← architecture decision records
│           └── README.md
└── aiwiki/                           ← code-level navigation for AI
```

The glossary and ADR directory already exist. Update them inline as terms and decisions crystallize during the session.

## During the session

### Challenge against the glossary

When the user uses a term that conflicts with the existing language in `product/glossary.md`, call it out immediately. "Your glossary defines 'cancellation' as X, but you seem to mean Y — which is it?"

### Sharpen fuzzy language

When the user uses vague or overloaded terms, propose a precise canonical term. "You're saying 'account' — do you mean the Customer or the User? Those are different things."

### Discuss concrete scenarios

When domain relationships are being discussed, stress-test them with specific scenarios. Invent scenarios that probe edge cases and force the user to be precise about the boundaries between concepts.

### Cross-reference with code

When the user states how something works, check whether the code agrees. If you find a contradiction, surface it: "Your code cancels entire Orders, but you just said partial cancellation is possible — which is right?"

### Update product/glossary.md inline

When a term is resolved, update `product/glossary.md` right there. Don't batch these up — capture them as they happen. Use the format in [GLOSSARY-FORMAT.md](./GLOSSARY-FORMAT.md).

Don't couple the glossary to implementation details. Only include terms that are meaningful to domain experts or that prevent ambiguity for AI agents.

### Offer ADRs sparingly

Only offer to create an ADR when all three are true:

1. **Hard to reverse** — the cost of changing your mind later is meaningful
2. **Surprising without context** — a future reader will wonder "why did they do it this way?"
3. **The result of a real trade-off** — there were genuine alternatives and you picked one for specific reasons

If any of the three is missing, skip the ADR. Use the format in [ADR-FORMAT.md](./ADR-FORMAT.md).

</supporting-info>