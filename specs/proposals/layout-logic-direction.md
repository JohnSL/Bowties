# Layout Logic: One Model, Several Places to Run

Status: **direction, not a feature spec** (2026-12-27). Each step below needs its own
proposal or spec. The first is
[Tower LCC+Q Logic, Starting with APB](tower-stl-logic-proposal.md).

## Purpose

Bowties facilities need logic: which aspect a signal shows, which direction holds a
single-track section. Today that logic can only be Signal LCC settings. This document sets
the direction for running it in other places, and for letting modelers write their own.

## Direction

Facilities and custom logic both produce one **logic model**. Each place that can run logic
is a **target** with its own way of using the model.

```
  Facilities (ABS, APB, ...)      Custom logic (a small language)
                  \                 /
                    logic model
          /          |          |           \
   Signal LCC    Tower STL   computer    future node
```

The logic model describes behavior: named inputs and outputs, conditions, stored states and
timers. It has no board addresses, event IDs or STL in it. Connecting its names to channels,
events and addresses is a separate step for each target.

## Targets

| Target | How it uses the model | Good for | Limits |
|---|---|---|---|
| Signal LCC | Turned into conditionals and mast rules | Block signals, on the board that drives them | 32 conditionals, simple rules |
| Tower LCC+Q | Turned into STL | Stored states, delays, logic across many inputs | 16 groups of 256 characters, no counters or math |
| Computer | Run directly | Large or complex logic, and boards that can't choose aspects themselves | Works only while the computer is running and connected |
| Future node | Run from a compact form of the model | Computer-level logic without a computer | Doesn't exist |

The first use for the computer target is a layout that **doesn't use JMRI**, such as one with
a TCS command station. Bowties would be the only layout software running.

JMRI's LogixNG is a target in the earlier [app vision](app-ux-vision/app-ux-vision.md) and
its [feasibility study](app-ux-vision/app-ux-vision-feasibility.md). It could still be added.
It is not part of the order below.

## Principles

1. **STL is an output, never the shared form.** The computer runs the model, not STL, so it
   doesn't inherit the Tower's addresses and size limits.
2. **Targets are not equal, and Bowties says so.** When logic doesn't fit or can't be
   expressed on a target, Bowties explains why before anything is written.
3. **Bowties chooses where each part runs, and the modeler can change it.** One facility may
   use several targets. In APB, the Tower tracks direction and the Signal LCC chooses
   aspects.
4. **The same logic behaves the same way everywhere.** Tests run the model and the generated
   program side by side and require them to agree.
5. **Unknown means safe.** Every stored state starts at its safe value, and signals show Stop
   until the inputs they depend on are known.
6. **The model grows from real uses.** A feature is added when a facility or an agreed
   example needs it.

## Running on the Computer

Many modelers already run signaling from a computer with JMRI, so depending on one is
acceptable. A design still has to cover:

- **Starting and reconnecting**: ask for the state of every input, and treat it as unknown
  until answered. The [live state proposal](../025-live-block-signal-state/live-block-and-signal-state-proposal.md) needs
  the same queries for blocks and could supply them.
- **Being a good node**: send events when outputs change, and answer other nodes that ask for
  the current state.
- **Failure**: decide what signals should do when the computer stops or loses the bus. By
  default a signal is likely to stay on its last aspect, which may be Clear.
- **Lifetime**: decide whether logic stops when the Bowties window closes, or runs in a
  background service.
- **Aspect rules**: boards that can't choose aspects need the full rules, not only "held".
- **No JMRI to rely on**: Bowties must connect to the layout directly and do everything the
  logic needs itself.

Speed is not expected to be a concern. The Tower runs its whole program every 20 ms, and the
programs are small.

## Custom Logic

A modeler writes a small, readable language using the names already in the layout, never
`I0.0` or event IDs. It produces the same model, so it can run on any target that supports
what it uses. The editor would offer coloring, completion and errors in place.

Lighting, animation and custom interlocking are the likely uses. They need things APB
doesn't, such as sequences and repeating timers. A few real examples should be collected
before the language is designed.

Running STL that a modeler wrote by hand is not planned for any target except the Tower.

## Suggested Order

| Step | Result | Notes |
|---|---|---|
| 1. Tower logic | Logic model, STL generator and simulator, proven with APB | [Proposed](tower-stl-logic-proposal.md) |
| 2. Computer logic | ABS and APB run on the computer, for signals on boards other than the Signal LCC | Moves the ABS aspect rules into the model |
| 3. Custom logic | The language and its editor | Shaped by collected examples |
| 4. Future node | Logic runs on a purpose-built board | Only if still wanted |

Steps 2 and 3 can swap, depending on which one modelers want more.

**ABS stays as it is during step 1.** Its compiler writes Signal LCC settings directly and
works. Moving its aspect rules into the model is worth doing when ABS gets a second target,
and not before.

## Open Questions

1. **What is on the first layout?** Which TCS equipment, how Bowties connects to it, and
   which boards detect trains and drive signals. The answers shape step 2.
2. **Can Bowties and JMRI both run logic on one layout?** The first use avoids this, because
   JMRI isn't there. Until it is answered, Bowties should tell modelers not to have both
   control the same signals.
3. **How much choice of target should a modeler see?** A default with an override, or a
   required choice?
4. **Compact form for a future node**: this could also be what the computer runs. Decide
   when step 4 is real. Until then, running the model directly is simpler.

## Decisions to Record Later

The logic model as the shared form, and how a facility's parts are assigned to targets, each
probably need an ADR. Write them when step 1 is planned and step 2 is specified.
