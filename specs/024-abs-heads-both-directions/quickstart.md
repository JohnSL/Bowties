# Quickstart: Checking Three-Pin Signals and Both Directions

**Spec**: [spec.md](spec.md) | **Plan**: [plan.md](plan.md)

## Automated checks

Run from PowerShell at the repository root, with an uppercase drive letter (`D:\`):

```powershell
cargo test --locked --manifest-path bowties-core/Cargo.toml
Push-Location app; npm run check; Pop-Location
pwsh -NoProfile -File .\app\run-all-tests.ps1
```

## Bench setup

- Start with a copy of the `2026-12-25 ABS 3-LED` layout.
- Connect Tower LCC detector inputs 1 to 4 to B1 to B4.
- Use two Signal LCCs. The Panel already has the four block LEDs.
- Record results in `evidence/`, including any board behavior that contradicts the spec.

## Story 1: three-pin types

1. Create a two-block, one-direction facility with **Searchlight, three LEDs**.
2. Pick H1 for the first signal and H2 for the second. Check that each lunar pin stays free.
3. Move one yellow lamp, then move it back. Only that lamp changes.
4. Save while connected, then check all four occupancy combinations:

   | B1 | B2 | First signal | Second signal |
   |---|---|---|---|
   | clear | clear | Clear | Clear |
   | occupied | clear | Stop | Clear |
   | clear | occupied | Approach | Stop |
   | occupied | occupied | Stop | Stop |

5. Repeat step 4 for the two-LED searchlight, where Approach lights both LEDs, and for the other
   three-pin types. Checking which pins are on is enough.
6. On a header with one needed pin in use, check that the reason is visible and that Narrator reads it.
7. Open a layout saved by the previous release. Edit a facility and choose Done. There are no unsaved changes.

## Story 2: change type

1. Change a saved two-LED facility to three LEDs. Red and green keep their pins, and Done waits for yellow.
2. Switch to two LEDs and back. The yellow pins return.
3. Save and check every aspect.
4. Change from three LEDs to a color light and save. No board setting is written.
5. Change a yellow pin with JMRI and re-read the board. The message names the signal and lamp.
6. Change back to two LEDs and save. A Panel can now use the old yellow pins.

## Story 3: two facilities and a Panel

1. Put the Panel's four block LEDs on lunar pins, since the eight heads use every header. Then build
   the Eastward and Westward facilities from the spec. Pick eight headers (SC-003).
2. Save and check that 28 pins are used and four are free.
3. Check all five rows of the [bench table](spec.md#bench-expectations) and the block LEDs.
4. Run a train each way, then occupy two blocks at once.
5. Edit one signal facility, save, and repeat two rows. Remove it, and check the other and the Panel.

## Story 4: one facility

1. Replace both signal facilities with one **Both directions** facility for B1 to B4 on the same pins.
2. Check all 16 occupancy combinations (SC-005). A signal shows Stop if its block is occupied,
   Approach if its next signal shows Stop, and otherwise Clear.
3. In a copy, open a saved **one-direction** facility and change it to westward. Add the second
   direction. The original signals keep their names and pins, and only the new ones need wiring.
4. Reorder, join, separate, add and remove blocks, saving after each. Check every signal's name and pins.
5. Return to One direction and save. The against-list signals are gone and their pins are free.
