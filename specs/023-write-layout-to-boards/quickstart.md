# Quickstart: Checking Write Layout to Boards

## Turn on the command

```powershell
cd app
$env:BOWTIES_ADVANCED = '1'
npm run tauri dev
```

The Tools menu then contains **Write Layout to Boards…**. Clear the variable with `Remove-Item Env:BOWTIES_ADVANCED` and start Bowties again to confirm that the item is gone.

## Automated checks

From the repository root:

```powershell
cargo test --manifest-path bowties-core/Cargo.toml
cd app; npm run check
pwsh -NoProfile -File .\run-all-tests.ps1
```

Run the frontend tests from PowerShell with the drive letter in upper case (`D:\`).

## Bench checks, slice 1 (which boards)

1. **Skipped boards**: check one offline board, one placeholder, and a board whose firmware version changed after the layout was captured. Each says why, and the other boards are ready.
2. **Unsaved changes**: the command does not start, and says to save or discard first.

## Bench checks, slice 2 (compare)

Use copies of the layouts. Record a file hash of the layout folder first:

```powershell
Get-ChildItem <layout folder> -Recurse -File | Get-FileHash | Sort-Object Path
```

1. **Matching boards**: capture a layout, then compare. The boards match. Any difference here is a bug, or a field that the board changes by itself; note which field.
2. **Two changes**: change two fields on one board with JMRI, then compare. Exactly those two are listed, with the correct values on each side.
3. **Nothing changed**: close the dialog. The layout shows no unsaved changes and the file hashes are the same.
4. **Pending Change**: save an edit offline, connect, and compare. The planned value is the layout value.
5. **TCS status fields**: Track Voltage, Track Status and the other Status fields are never listed. They are read-only in the editor, and no TCS board appears in the Add board picker.
6. **Unplugged while reading**: that board is "not read", and the others still have results.
7. **Cancel** while values are being read.
8. **Older layout**: compare a layout captured before commit `2ec0ad2`. Misaddressed fields are counted as not comparable, not listed as differences.

## Bench checks, slice 3 (overwrite)

1. **Switch layouts**: with layout A on the boards, open layout B, overwrite, wait for the boards to restart, then choose Compare again. There are no differences.
2. **Switch back** to layout A the same way. Every compared field holds A's value (SC-003).
3. **Layout untouched**: the file hashes of both layouts are the same as before (SC-004).
4. **Update Complete**: in a trace, each written board receives exactly one, after its last write.
5. **Unplug a board** partway. It fails once, and the run goes on to the next board.
6. **Pull the connection** partway. The run ends with a failure for each remaining board. Reconnect, run the command again and finish.
7. **Pending Change**: after a write it is still waiting. Sync to Bus then clears it as already applied.
8. **After the restart**: the Sync Panel does not open over the dialog.
