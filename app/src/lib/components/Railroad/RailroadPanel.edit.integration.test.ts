/**
 * Spec 020 / E2a-T1 — edit a saved Automatic Block Signals facility end to end
 * through the Facilities card: real stores and orchestrators, IPC mocked only.
 * The layout starts as loaded from disk (seeded baseline), not built through the editor.
 */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { layoutStore } from '$lib/stores/layout.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import { MismatchRefreshOrchestrator } from '$lib/orchestration/mismatchRefreshOrchestrator.svelte';
import { syncLayoutDraftsToBackend } from '$lib/orchestration/facilityOrchestrator';
import { getLayoutMismatches } from '$lib/api/reread';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { channelsStore } from '$lib/stores/channels.svelte';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { behaviorTemplatesStore } from '$lib/stores/behaviorTemplates.svelte';
import { configChangesStore } from '$lib/stores/configChanges.svelte';
import { facilityDiagramsStore } from '$lib/stores/facilityDiagrams.svelte';
import { cancelBlockSignalsEditor } from '$lib/orchestration/blockSignalsEditorOrchestrator';
import { effectiveNodeStore } from '$lib/layout';
import type { ComposeBlockSignalsRequest } from '$lib/api/signaling';
import SaveControls from '../ElementCardDeck/SaveControls.svelte';
import NodeOverview from '../NodeOverview/NodeOverview.svelte';
import { wiringFacts } from '../Panel/panelEditorTestSupport';
import {
  addBlock,
  chooseWiringNode,
  layoutCheckWithBoardPins,
  mockIpc,
  openEditor,
  releaseOutsideIpc,
  removalIpc,
  panelIpc,
  seedSavedPanel,
  renderRailroadPanel,
  SAVED_FACILITY_ID,
  SAVED_FACILITY_NAME,
  SAVED_SIGNAL_CHANNEL_ID,
  SAVED_AGAINST_CHANNEL_ID,
  seedSavedBlockSignals,
  seedSignalNodeTree,
  SIGNAL_NODE,
  signalIpc,
} from './railroadPanelTestSupport';

const invoke = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({ invoke }));

describe('Edit a saved Automatic Block Signals facility (E2a-T1)', () => {
  let editValue = 3;
  /** The pins the fake board shows for the saved signal; the layout check reports them. */
  let board = { stop: 3, clear: 1 };
  let refresh: MismatchRefreshOrchestrator;

  beforeEach(async () => {
    channelsStore.reset();
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
    configChangesStore.clearAllDrafts();
    cancelBlockSignalsEditor();
    invoke.mockReset();
    editValue = 3;
    board = { stop: 3, clear: 1 };
    seedSavedBlockSignals();
    mockIpc(invoke, {
      ...signalIpc(() => [], () => editValue),
      get_layout_mismatches: () => layoutCheckWithBoardPins(board),
    });
    await renderRailroadPanel();
    render(SaveControls, { props: { toolbar: true } });
    // the layout is open and the check's single refresh owner follows the drafts
    layoutStore.setActiveContext({ layoutId: 'L', rootPath: '', mode: 'legacy_file', pendingChangeCount: 0 });
    refresh = new MismatchRefreshOrchestrator({
      push: syncLayoutDraftsToBackend,
      getLayoutMismatches,
      getManagedFields: async () => ({ owners: [] }),
      listenLayoutStateChanged: async () => () => {},
    });
    await refresh.start();
  });

  afterEach(() => {
    refresh.stop();
    mismatchesStore.reset();
    layoutStore.reset();
  });

  const signalRow = () => within(screen.getByRole('table')).getByText('Cedar Hill East').closest('tr')!;
  const editorDialog = () => screen.queryByRole('dialog', { name: /edit automatic block signals/i });

  it('reopens on the saved choices, stages new pins on the same channel, and Discard restores them', { timeout: 20000 }, async () => {
    expect(effectiveNodeStore.isDirty).toBe(false);
    await waitFor(() => expect(signalRow()).toHaveTextContent('#3 / #1'));

    await fireEvent.click(within(screen.getByTestId('facility-card')).getByRole('button', { name: 'Edit facility' }));
    const editor = await screen.findByRole('dialog', { name: /edit automatic block signals/i });
    expect(within(editor).getByLabelText('Name')).toHaveValue(SAVED_FACILITY_NAME);
    expect(within(within(editor).getByRole('table')).getByText('Cedar Hill')).toBeInTheDocument();

    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Aspects' }));
    await fireEvent.click(await within(editor).findByRole('button', { name: 'Next: Appearance' }));
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Wiring' }));

    // the saved wiring is shown: node, red and green pins
    expect(await within(editor).findByRole('button', { name: /Runs on.*02\.01\.57\.00\.00\.01/ })).toBeInTheDocument();
    const grid = await within(editor).findByRole('group', { name: 'Pins on 02.01.57.00.00.01' });
    expect(within(grid).getByRole('button', { name: 'H1-R: This signal' })).toBeInTheDocument();
    expect(within(grid).getByRole('button', { name: '#1 H1-G: This signal' })).toBeInTheDocument();

    // change red then green
    editValue = 5;
    board = { stop: 2, clear: 4 };
    await fireEvent.click(within(grid).getByRole('button', { name: '#2 H2-R: Free' }));
    await fireEvent.click(within(editor).getByRole('button', { name: /Green lamp/ }));
    await fireEvent.click(within(grid).getByRole('button', { name: '#4 H2-G: Free' }));
    const done = within(editor).getByRole('button', { name: 'Done' });
    await waitFor(() => expect(done).toBeEnabled());
    await fireEvent.click(done);
    await waitFor(() => expect(editorDialog()).not.toBeInTheDocument());

    // compose carried the facility id; the same channel is rebound and still used by the facility
    const composes = invoke.mock.calls.filter(([command]) => command === 'compose_block_signals');
    expect((composes[composes.length - 1][1] as { request: ComposeBlockSignalsRequest }).request.facilityId).toBe(SAVED_FACILITY_ID);
    expect(channelsStore.channels.filter((c) => c.name === 'Cedar Hill East').map((c) => c.id)).toEqual([SAVED_SIGNAL_CHANNEL_ID]);
    // the row shows the board's pins from the layout check, which refreshes after the staged change
    await waitFor(() => expect(signalRow()).toHaveTextContent('#2 / #4'));
    expect(signalRow()).toHaveTextContent(`${SAVED_FACILITY_NAME} / signals`);

    // the change is unsaved board configuration only: the channel keeps no pins, so it stages no channel edit
    const toolbar = screen.getByRole('group', { name: 'Configuration save controls' });
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ channels: 0, config: 1, configNodes: 1 });

    // Discard restores the saved pins
    board = { stop: 3, clear: 1 };
    await fireEvent.click(within(toolbar).getByRole('button', { name: 'Discard pending changes' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Revert' }));
    await waitFor(() => expect(signalRow()).toHaveTextContent('#3 / #1'));
    expect(signalRow()).toHaveTextContent(`${SAVED_FACILITY_NAME} / signals`);
    expect(effectiveNodeStore.isDirty).toBe(false);
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ channels: 0, config: 0 });
  });

  it('renaming the facility alone stages no configuration edits', async () => {
    await fireEvent.click(within(screen.getByTestId('facility-card')).getByRole('button', { name: 'Rename facility' }));
    const input = screen.getByLabelText('Edit facility name');
    await fireEvent.input(input, { target: { value: 'Cedar Hill Main' } });
    await fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByRole('group', { name: 'Configuration save controls' });
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ facilities: 1, config: 0, configNodes: 0, channels: 0 });
  });
});

describe('Remove a saved Automatic Block Signals facility (E2b-T1)', () => {
  beforeEach(async () => {
    channelsStore.reset();
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
    configChangesStore.clearAllDrafts();
    cancelBlockSignalsEditor();
    invoke.mockReset();
    seedSavedBlockSignals();
  });

  async function setup(ipc: ReturnType<typeof removalIpc>) {
    seedSignalNodeTree();
    mockIpc(invoke, ipc);
    await renderRailroadPanel();
    render(SaveControls, { props: { toolbar: true } });
  }

  const card = () => screen.queryByTestId('facility-card');
  const signalRow = () => within(screen.getByRole('table')).queryByText('Cedar Hill East');
  const removeDialog = () => screen.queryByRole('alertdialog', { name: `Remove ${SAVED_FACILITY_NAME}?` });
  const openRemove = async () => {
    await fireEvent.click(within(screen.getByTestId('facility-card')).getByRole('button', { name: 'Delete facility' }));
    return screen.findByRole('alertdialog', { name: `Remove ${SAVED_FACILITY_NAME}?` });
  };

  it('confirms first, stages the release edits with the removal, and Discard restores everything', { timeout: 20000 }, async () => {
    await setup(removalIpc());
    expect(effectiveNodeStore.isDirty).toBe(false);

    const dialog = await openRemove();
    expect(within(dialog).getByText(/02\.01\.57\.00\.00\.01/)).toBeInTheDocument();
    expect(within(dialog).getByText(/resets Mast 1 and Logic 1/)).toBeInTheDocument();

    // Cancel changes nothing
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(removeDialog()).not.toBeInTheDocument());
    expect(card()).toBeInTheDocument();
    expect(effectiveNodeStore.isDirty).toBe(false);

    // Remove stages the release edits and removes the facility and its channel
    await openRemove();
    await fireEvent.click(within(removeDialog()!).getByRole('button', { name: 'Remove' }));
    await waitFor(() => expect(card()).not.toBeInTheDocument());
    expect(removeDialog()).not.toBeInTheDocument();
    expect(signalRow()).not.toBeInTheDocument();
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ config: 7, configNodes: 1, facilities: 1, channels: 1 });
    const toolbar = await screen.findByRole('group', { name: 'Configuration save controls' });

    // Discard restores the facility card and its channel
    await fireEvent.click(within(toolbar).getByRole('button', { name: 'Discard pending changes' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Revert' }));
    await waitFor(() => expect(card()).toBeInTheDocument());
    expect(signalRow()).toBeInTheDocument();
    expect(effectiveNodeStore.isDirty).toBe(false);
  });

  it('when the board cannot be reset, shows why and removes without resetting it', { timeout: 20000 }, async () => {
    const issue = {
      code: 'hardwareUnavailable',
      signalId: null,
      nodeKey: SIGNAL_NODE,
      detail: 'unavailable',
    };
    await setup(removalIpc(() => [issue]));

    await openRemove();
    const refused = await screen.findByRole('alert');
    expect(refused).toHaveTextContent('The Signal LCC settings could not be read');
    expect(card()).toBeInTheDocument();
    expect(effectiveNodeStore.isDirty).toBe(false);

    await fireEvent.click(within(removeDialog()!).getByRole('button', { name: 'Remove without resetting the board' }));
    await waitFor(() => expect(card()).not.toBeInTheDocument());
    expect(signalRow()).not.toBeInTheDocument();
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ config: 0, facilities: 1, channels: 1 });
  });
});

describe('Reopen and remove a saved three-LED facility (Spec 024 / S2)', () => {
  beforeEach(async () => {
    channelsStore.reset();
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
    configChangesStore.clearAllDrafts();
    facilityDiagramsStore.reset();
    cancelBlockSignalsEditor();
    invoke.mockReset();
    seedSavedBlockSignals('searchlightThreeLed');
    seedSignalNodeTree();
    // the board already matches the saved record, so compose plans no edits
    const unchanged = signalIpc().compose_block_signals;
    mockIpc(invoke, {
      ...removalIpc(),
      compose_block_signals: (args: unknown) => ({ ...(unchanged(args) as object), edits: [] }),
    });
    await renderRailroadPanel();
    render(SaveControls, { props: { toolbar: true } });
  });

  const card = () => screen.getByTestId('facility-card');

  it('reopens with its type chosen and all three pins, and Done without a change leaves nothing to save', { timeout: 20000 }, async () => {
    expect(await within(card()).findByLabelText('Track and signals for eastward travel')).toHaveTextContent('Cedar Hill East');

    await fireEvent.click(within(card()).getByRole('button', { name: 'Edit facility' }));
    const editor = await screen.findByRole('dialog', { name: /edit automatic block signals/i });
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Aspects' }));
    await fireEvent.click(await within(editor).findByRole('button', { name: 'Next: Appearance' }));
    const chosen = within(editor).getByRole('radio', { name: /^Searchlight, three LEDs/ });
    expect(chosen).toBeChecked();
    expect(chosen).toBeEnabled();

    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Wiring' }));
    const lamps = await within(editor).findByRole('region', { name: 'Lamps' });
    for (const lamp of [/^Red lamp: H1-R/, /^Yellow lamp: #2 H2-R/, /^Green lamp: #1 H1-G/]) {
      expect(await within(lamps).findByRole('button', { name: lamp })).toBeInTheDocument();
    }
    const done = within(editor).getByRole('button', { name: 'Done' });
    await waitFor(() => expect(done).toBeEnabled());
    await fireEvent.click(done);
    await waitFor(() => expect(screen.queryByRole('dialog', { name: /automatic block signals/i })).not.toBeInTheDocument());

    expect(effectiveNodeStore.isDirty).toBe(false);
    expect(facilitiesStore.collectDeltas()).toEqual([]);
    expect(configChangesStore.draftEntries()).toEqual([]);
    expect(screen.queryByRole('group', { name: 'Configuration save controls' })).not.toBeInTheDocument();
  });

  it('confirms, then removes the facility and its signal channel', { timeout: 20000 }, async () => {
    await fireEvent.click(within(card()).getByRole('button', { name: 'Delete facility' }));
    const dialog = await screen.findByRole('alertdialog', { name: `Remove ${SAVED_FACILITY_NAME}?` });
    expect(facilitiesStore.isEmpty).toBe(false);
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Remove' }));

    await waitFor(() => expect(screen.queryByTestId('facility-card')).not.toBeInTheDocument());
    expect(within(screen.getByRole('table')).queryByText('Cedar Hill East')).not.toBeInTheDocument();
    expect(channelsStore.channels.map((c) => c.id)).not.toContain(SAVED_SIGNAL_CHANNEL_ID);
    expect(facilitiesStore.collectDeltas()).toContainEqual({ type: 'deleteFacility', facilityId: SAVED_FACILITY_ID });
  });
});

describe('Release a pin used outside Bowties (E2c-T1)', () => {
  beforeEach(() => {
    channelsStore.reset();
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
    configChangesStore.clearAllDrafts();
    cancelBlockSignalsEditor();
    invoke.mockReset();
  });

  /** Open the editor on Wiring for a new facility, click the pin Mast 2 holds and confirm its release. */
  async function releaseHeldPin() {
    seedSignalNodeTree();
    const editor = await openEditor(invoke, 'Cedar Hill — Eastward', undefined, releaseOutsideIpc());
    render(SaveControls, { props: { toolbar: true } });
    await addBlock('Cedar Hill');
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Aspects' }));
    await fireEvent.click(await within(editor).findByRole('button', { name: 'Next: Appearance' }));
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Wiring' }));
    await chooseWiringNode(editor);
    const grid = await within(editor).findByRole('group', { name: 'Pins on 02.01.57.00.00.01' });
    await fireEvent.click(within(grid).getByRole('button', { name: /#3 H3-R/ }));
    const card = within(editor).getByRole('region', { name: 'Mast 2, not managed by Bowties' });
    expect(card).toHaveTextContent('Aspects set by Logic 1');
    await fireEvent.click(within(card).getByRole('button', { name: 'Release and use…' }));
    expect(card).toHaveTextContent('Release Mast 2? All 2 of its pins (#3 H3-R, #4 H3-G) become free, and Mast 2, Logic 1 are reset when you save.');
    await fireEvent.click(within(card).getByRole('button', { name: 'Release and put Red on #3 H3-R' }));
    return { editor, grid };
  }

  const requestsTo = (command: string) =>
    invoke.mock.calls
      .filter(([name]) => name === command)
      .map(([, args]) => (args as { request: { release?: Array<{ owner: string }> } }).request);

  it('releases the owner with the facility, stages its resets with fresh IDs, and Discard restores them', { timeout: 20000 }, async () => {
    const { editor, grid } = await releaseHeldPin();

    await waitFor(() => expect(within(grid).getByRole('button', { name: '#3 H3-R: This signal' })).toBeInTheDocument());
    expect(within(grid).getByRole('button', { name: '#4 H3-G: Free' })).toBeInTheDocument();
    expect(within(editor).queryByRole('region', { name: /not managed by Bowties/ })).not.toBeInTheDocument();
    const previews = requestsTo('preview_block_signals');
    expect(previews[previews.length - 1].release).toEqual([{ nodeKey: SIGNAL_NODE, owner: 'Mast 2' }]);

    await fireEvent.click(within(grid).getByRole('button', { name: /#1 H1-G/ }));
    const done = within(editor).getByRole('button', { name: 'Done' });
    await waitFor(() => expect(done).toBeEnabled());
    await fireEvent.click(done);
    await waitFor(() => expect(screen.queryByRole('dialog', { name: /automatic block signals/i })).not.toBeInTheDocument());

    const composes = requestsTo('compose_block_signals');
    expect(composes[composes.length - 1].release).toEqual([{ nodeKey: SIGNAL_NODE, owner: 'Mast 2' }]);

    // the mast edit, Mast 2's function reset and two fresh event IDs are unsaved changes
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ config: 4, configNodes: 1 });
    const toolbar = await screen.findByRole('group', { name: 'Configuration save controls' });

    await fireEvent.click(within(toolbar).getByRole('button', { name: 'Discard pending changes' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Revert' }));
    await waitFor(() => expect(effectiveNodeStore.isDirty).toBe(false));
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ config: 0 });
  });

  it('Cancel after releasing stages nothing', { timeout: 20000 }, async () => {
    const { editor } = await releaseHeldPin();
    await fireEvent.click(within(editor).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: /automatic block signals/i })).not.toBeInTheDocument());
    expect(effectiveNodeStore.isDirty).toBe(false);
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ config: 0, configNodes: 0 });
  });
});

describe('Add a second block to a saved facility (E3-T1)', () => {
  const FIRST_SIGNAL_ID = `signal:${SAVED_FACILITY_ID}:block:cedar:withList`;
  const SECOND_SIGNAL_ID = `signal:${SAVED_FACILITY_ID}:block:mill:withList`;
  const LINK_ADDRESS_EDIT = {
    nodeKey: SIGNAL_NODE,
    space: 253,
    address: 400,
    path: 'Track Circuits/Circuit[1]/Link Address',
    value: { type: 'eventId', bytes: [2, 1, 87, 0, 0, 1, 0, 2], hex: '0201570000010002' },
  };

  beforeEach(async () => {
    channelsStore.reset();
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
    configChangesStore.clearAllDrafts();
    cancelBlockSignalsEditor();
    invoke.mockReset();
    seedSavedBlockSignals();
    // Compose plans what the backend does for two blocks on one board: the first signal keeps mast 1
    // and gains Track Circuit 1 (a two-Logic group), the new signal takes mast 2 and one Logic.
    mockIpc(invoke, {
      ...signalIpc(),
      compose_block_signals: (args: unknown) => {
        const request = (args as { request: ComposeBlockSignalsRequest }).request;
        return {
          edits: [
            { nodeKey: SIGNAL_NODE, space: 253, address: 100, path: 'mast#1', value: { type: 'int', value: 3 } },
            LINK_ADDRESS_EDIT,
          ],
          style: 'two-driver-rg-signal', signalResources: [
            { signalId: FIRST_SIGNAL_ID, resources: { nodeKey: SIGNAL_NODE, mast: 1, trackCircuits: [1] } },
            { signalId: SECOND_SIGNAL_ID, resources: { nodeKey: SIGNAL_NODE, mast: 2, trackCircuits: [] } },
          ],
          logicPlacement: [{
            nodeKey: SIGNAL_NODE,
            groups: [
              { facilityId: request.facilityId, signalId: FIRST_SIGNAL_ID, first: 1, length: 2 },
              { facilityId: request.facilityId, signalId: SECOND_SIGNAL_ID, first: 3, length: 1 },
            ],
          }],
          issues: [],
        };
      },
    });
    await renderRailroadPanel();
    render(SaveControls, { props: { toolbar: true } });
  });

  it('keeps the first signal, stages the Track Circuit edit on Done, and shows unsaved changes', { timeout: 20000 }, async () => {
    await fireEvent.click(within(screen.getByTestId('facility-card')).getByRole('button', { name: 'Edit facility' }));
    const editor = await screen.findByRole('dialog', { name: /edit automatic block signals/i });
    await addBlock('Mill curve');
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Aspects' }));
    await fireEvent.click(await within(editor).findByRole('button', { name: 'Next: Appearance' }));
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Wiring' }));

    // wire the new signal on the same board
    await fireEvent.click(await within(editor).findByRole('button', { name: /Configure Mill curve East/ }));
    await chooseWiringNode(editor);
    const grid = await within(editor).findByRole('group', { name: 'Pins on 02.01.57.00.00.01' });
    await fireEvent.click(within(grid).getByRole('button', { name: /#2 H2-R/ }));
    await fireEvent.click(within(editor).getByRole('button', { name: /Green lamp/ }));
    await fireEvent.click(within(grid).getByRole('button', { name: /#4 H2-G/ }));
    const done = within(editor).getByRole('button', { name: 'Done' });
    await waitFor(() => expect(done).toBeEnabled());
    await fireEvent.click(done);
    await waitFor(() => expect(screen.queryByRole('dialog', { name: /automatic block signals/i })).not.toBeInTheDocument());

    // both signals are on the facility; the first keeps its id, name, channel and outputs
    const record = facilitiesStore.facilities.find((f) => f.facilityId === SAVED_FACILITY_ID)!.blockSignals!;
    expect(record.signals.map((s) => s.signalId)).toEqual([FIRST_SIGNAL_ID, SECOND_SIGNAL_ID]);
    expect(record.signals[0]).toMatchObject({ name: 'Cedar Hill East', channelId: SAVED_SIGNAL_CHANNEL_ID });
    expect(record.signals[0].resources).toEqual({ nodeKey: SIGNAL_NODE, mast: 1, trackCircuits: [1] });
    expect(record.signals[1].resources).toEqual({ nodeKey: SIGNAL_NODE, mast: 2, trackCircuits: [] });
    expect(channelsStore.channels.find((c) => c.id === SAVED_SIGNAL_CHANNEL_ID)?.binding).toEqual({
      kind: 'signalLccOutputs',
      nodeKey: SIGNAL_NODE,
    });
    expect(facilitiesStore.logicPlacement[0].groups.map((g) => [g.signalId, g.first, g.length])).toEqual([
      [FIRST_SIGNAL_ID, 1, 2],
      [SECOND_SIGNAL_ID, 3, 1],
    ]);

    // the Track Circuit edit rides the save path as an unsaved change
    await screen.findByRole('group', { name: 'Configuration save controls' });
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ config: 2, configNodes: 1 });
  });

  it('shows which signal needs attention when a block is added: Wiring needs attention and the new signal says "1 to resolve"', { timeout: 20000 }, async () => {
    await fireEvent.click(within(screen.getByTestId('facility-card')).getByRole('button', { name: 'Edit facility' }));
    const editor = await screen.findByRole('dialog', { name: /edit automatic block signals/i });
    await addBlock('Mill curve');
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Aspects' }));
    await fireEvent.click(await within(editor).findByRole('button', { name: 'Next: Appearance' }));
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Wiring' }));

    expect(within(editor).getByRole('button', { name: /Wiring, needs attention/ })).toBeInTheDocument();
    expect(await within(editor).findByText('1 of 2 signals wired')).toBeInTheDocument();
    expect(within(editor).getByRole('button', { name: /Configure Mill curve East; .*; 1 to resolve$/ })).toBeInTheDocument();
    await fireEvent.click(within(editor).getByRole('button', { name: /Next unwired signal/ }));
    expect(within(editor).getByRole('region', { name: 'Lamps' }).querySelector('[role="alert"]')).toHaveTextContent(/choose a signal lcc/i);
  });
});

describe('Change a saved two-LED facility to three pins (Spec 024 / S5)', () => {
  const PANEL_ID = 'p-fascia';
  const SIGNAL_ID = `signal:${SAVED_FACILITY_ID}:block:cedar:withList`;
  /** The fake layout check: the board's lamp pins, and whether pin 8 is also the Panel's. */
  let boardPins: Array<{ lamp: string; pin: number }>;
  let clash: boolean;
  let refresh: MismatchRefreshOrchestrator;
  const TWO_PINS = [{ lamp: 'stop', pin: 3 }, { lamp: 'clear', pin: 1 }];

  beforeEach(async () => {
    channelsStore.reset();
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
    configChangesStore.clearAllDrafts();
    facilityDiagramsStore.reset();
    cancelBlockSignalsEditor();
    invoke.mockReset();
    boardPins = TWO_PINS;
    clash = false;
    seedSavedBlockSignals();
    const panel = seedSavedPanel({
      facilityId: PANEL_ID, name: 'Fascia', nodeKey: SIGNAL_NODE, entries: [{ blockId: 'block:mill', row: 8 }],
    });
    facilitiesStore.hydrateBaseline([...facilitiesStore.facilities, panel], facilitiesStore.logicPlacement);
  });

  afterEach(() => {
    refresh.stop();
    mismatchesStore.reset();
    layoutStore.reset();
  });

  /** Pin 8 as the core reports it once Bowties gives it to the signal's Approach lamp. */
  const MAST_CLAIM = {
    kind: 'mast' as const, mast: 1, lamp: 'approach' as const,
    facility: { facilityId: SAVED_FACILITY_ID, name: SAVED_FACILITY_NAME }, partId: SIGNAL_ID,
  };

  async function open() {
    const facts = wiringFacts({ 8: MAST_CLAIM });
    facts.boards[0].nodeKey = SIGNAL_NODE;
    const { panel_wiring_facts, compose_panel, list_behavior_templates } = panelIpc(facts);
    const signals = signalIpc();
    mockIpc(invoke, {
      ...signals,
      panel_wiring_facts,
      compose_panel,
      list_behavior_templates: () => [
        ...(list_behavior_templates() as unknown[]),
        {
          templateId: 'automatic-block-signals',
          displayName: 'Automatic Block Signals',
          slots: [{ label: 'signals', displayLabel: 'signals', kind: 'consumer', requiredRole: 'signal-indication', minChannels: 1, maxChannels: null }],
          mapping: [],
        },
      ],
      get_layout_mismatches: () => ({
        mismatches: [],
        unchecked: [],
        pinClashes: clash
          ? [{ facilityId: PANEL_ID, entryId: `${PANEL_ID}:e0`, nodeKey: SIGNAL_NODE, pin: 8, claimant: MAST_CLAIM }]
          : [],
        signalBoardPins: { [SAVED_SIGNAL_CHANNEL_ID]: boardPins },
      }),
    });
    await renderRailroadPanel();
    render(SaveControls, { props: { toolbar: true } });
    layoutStore.setActiveContext({ layoutId: 'L', rootPath: '', mode: 'legacy_file', pendingChangeCount: 0 });
    refresh = new MismatchRefreshOrchestrator({
      push: syncLayoutDraftsToBackend,
      getLayoutMismatches,
      getManagedFields: async () => ({ owners: [] }),
      listenLayoutStateChanged: async () => () => {},
    });
    await refresh.start();
  }

  const signalRow = () => within(screen.getByRole('table')).getByText('Cedar Hill East').closest('tr')!;
  const cardOf = (name: string) =>
    screen.getAllByTestId(/^(facility|panel)-card$/).find((card) => within(card).queryByText(name))!;
  const savedType = () =>
    facilitiesStore.facilities.find((f) => f.facilityId === SAVED_FACILITY_ID)!.blockSignals!.settings.signalType;
  const channelStyle = () => channelsStore.channels.find((c) => c.id === SAVED_SIGNAL_CHANNEL_ID)!.style;

  it.each([
    {
      radio: /^Searchlight, three LEDs/, type: 'searchlightThreeLed',
      stop: 'Red lamp', approach: 'Yellow lamp', clear: 'Green lamp', claimant: 'Yellow',
    },
    {
      radio: /^Position light/, type: 'positionLight',
      stop: 'Horizontal row', approach: 'Diagonal row', clear: 'Vertical row', claimant: 'Diagonal row',
    },
  ])('to $type: keeps two pins, waits for the third, stays unsaved with its new names, and Discard restores', { timeout: 30000 }, async (to) => {
    await open();
    expect(effectiveNodeStore.isDirty).toBe(false);
    await waitFor(() => expect(signalRow()).toHaveTextContent('#3 / #1'));

    await fireEvent.click(within(cardOf(SAVED_FACILITY_NAME)).getByRole('button', { name: 'Edit facility' }));
    const editor = await screen.findByRole('dialog', { name: /edit automatic block signals/i });
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Aspects' }));
    await fireEvent.click(await within(editor).findByRole('button', { name: 'Next: Appearance' }));
    await fireEvent.click(within(editor).getByRole('radio', { name: to.radio }));
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Wiring' }));

    // red and green keep their pins, the third lamp has none and Done waits for it
    const lamps = await within(editor).findByRole('region', { name: 'Lamps' });
    for (const name of [`${to.stop}: H1-R`, `${to.approach}: No pin`, `${to.clear}: #1 H1-G`]) {
      expect(await within(lamps).findByRole('button', { name: new RegExp(`^${name}`) })).toBeInTheDocument();
    }
    const done = within(editor).getByRole('button', { name: 'Done' });
    expect(done).toBeDisabled();
    await fireEvent.click(within(lamps).getByRole('button', { name: new RegExp(`^${to.approach}`) }));
    const grid = within(editor).getByRole('group', { name: 'Pins on 02.01.57.00.00.01' });
    await fireEvent.click(within(grid).getByRole('button', { name: /#2 H2-R/ }));
    await waitFor(() => expect(done).toBeEnabled());
    boardPins = [{ lamp: 'stop', pin: 3 }, { lamp: 'approach', pin: 2 }, { lamp: 'clear', pin: 1 }];
    clash = true;
    await fireEvent.click(done);
    await waitFor(() => expect(screen.queryByRole('dialog', { name: /automatic block signals/i })).not.toBeInTheDocument());

    // what Save would write: the new type and the channel's three-lamp style
    expect(savedType()).toBe(to.type);
    expect(channelStyle()).toBe('three-lamp-signal');
    expect(channelsStore.collectDeltas()).toContainEqual(expect.objectContaining({
      type: 'setChannelBinding', channelId: SAVED_SIGNAL_CHANNEL_ID, style: 'three-lamp-signal',
    }));
    expect(signalRow()).toHaveTextContent('three-lamp-signal');
    await waitFor(() => expect(signalRow()).toHaveTextContent('#3 / #2 / #1'));
    expect(effectiveNodeStore.isDirty).toBe(true);
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ facilities: 1, channels: 1 });
    const toolbar = screen.getByRole('group', { name: 'Configuration save controls' });
    expect(within(toolbar).getByRole('button', { name: 'Save' })).toBeEnabled();

    // before Save, the Panel card and its pin map name the third lamp by the new type
    const named = `Cedar Hill East · ${to.claimant} (${SAVED_FACILITY_NAME})`;
    await waitFor(() => expect(
      within(within(cardOf('Fascia')).getByTestId('panel-tile')).getByTestId('attention-mark').closest('[title]')!.getAttribute('title'),
    ).toContain(`is also used by ${named}`));
    await fireEvent.click(within(cardOf('Fascia')).getByRole('button', { name: 'Edit facility' }));
    const panel = await screen.findByRole('dialog', { name: 'Fascia' });
    await fireEvent.click(within(panel).getByRole('button', { name: 'Next: Wiring' }));
    await fireEvent.click(await within(panel).findByRole('option', { name: /Mill curve/ }));
    expect(await within(panel).findByRole('button', { name: /^#8 H2-L/ }))
      .toHaveAccessibleName(`#8 H2-L: Used by ${named}`);
    await fireEvent.click(within(panel).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Fascia' })).not.toBeInTheDocument());

    boardPins = TWO_PINS;
    clash = false;
    await fireEvent.click(within(toolbar).getByRole('button', { name: 'Discard pending changes' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Revert' }));
    await waitFor(() => expect(signalRow()).toHaveTextContent('#3 / #1'));
    expect(savedType()).toBe('searchlightTwoLed');
    expect(channelStyle()).toBe('two-driver-rg-signal');
    expect(effectiveNodeStore.isDirty).toBe(false);
    expect(channelsStore.collectDeltas()).toEqual([]);
    expect(facilitiesStore.collectDeltas()).toEqual([]);
    expect(configChangesStore.draftEntries()).toEqual([]);
  });
});

describe('An outside change to a saved three-LED signal\'s Approach pin (Spec 024 / S5)', () => {
  const SIGNAL_ID = `signal:${SAVED_FACILITY_ID}:block:cedar:withList`;
  const drift = {
    nodeKey: SIGNAL_NODE, path: 'seg:0/elem:0', space: 253, offset: '0x00000010', elementPath: ['seg:0', 'elem:0'],
    kind: 'valueBreaksRule' as const, effectiveValue: '4', rule: { kind: 'fixed' as const, value: '2' },
    owner: {
      kind: 'facility' as const, facilityId: SAVED_FACILITY_ID, name: SAVED_FACILITY_NAME, partId: SIGNAL_ID,
      role: { kind: 'signalLamp' as const, lamp: 'approach' as const, lampIndex: 1, aspect: 'approach' as const },
    },
    restoreValue: '2', resolutions: ['restore' as const, 'changeSetup' as const, 'leave' as const], explanations: ['Required by it'],
  };

  beforeEach(async () => {
    channelsStore.reset();
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
    configChangesStore.clearAllDrafts();
    facilityDiagramsStore.reset();
    cancelBlockSignalsEditor();
    invoke.mockReset();
    seedSavedBlockSignals('searchlightThreeLed');
    mockIpc(invoke, signalIpc());
    mismatchesStore.replace({
      mismatches: [drift], unchecked: [], pinClashes: [],
      signalBoardPins: {
        [SAVED_SIGNAL_CHANNEL_ID]: [{ lamp: 'stop', pin: 3 }, { lamp: 'approach', pin: 4 }, { lamp: 'clear', pin: 1 }],
      },
    }, 1);
    await renderRailroadPanel();
  });

  afterEach(() => mismatchesStore.reset());

  it('marks the signal on the card, shows its Approach pin in the channel row and names signal and yellow lamp on Wiring', { timeout: 20000 }, async () => {
    const card = screen.getByTestId('facility-card');
    expect(within(card).getByTestId('attention-summary')).toHaveTextContent('1 needs attention');
    await waitFor(() => expect(within(card).getByText('Cedar Hill East has a warning')).toBeInTheDocument());
    const row = within(screen.getByRole('table')).getByText('Cedar Hill East').closest('tr')!;
    expect(row).toHaveTextContent('#3 / #4 / #1');

    await fireEvent.click(within(card).getByRole('button', { name: 'Edit facility' }));
    const editor = await screen.findByRole('dialog', { name: /edit automatic block signals/i });
    await fireEvent.click(within(editor).getByRole('button', { name: /Wiring/ }));
    await fireEvent.click(await within(editor).findByRole('button', { name: /^Yellow lamp.*has a warning/ }));
    expect((await within(editor).findAllByText(/Cedar Hill East's Yellow lamp · Approach is 4; the saved setting is 2\./)).length)
      .toBeGreaterThan(0);
  });

  it('names the yellow lamp in the node overview field mismatch', () => {
    render(NodeOverview, { props: { nodeId: SIGNAL_NODE, mismatches: [drift] } });
    const list = screen.getByRole('region', { name: "Doesn't match the board" });
    expect(list).toHaveTextContent('Yellow lamp · Approach');
    expect(list).toHaveTextContent(SAVED_FACILITY_NAME);
  });
});

describe('Add and remove the second direction of a saved facility (Spec 024 / S8)', () => {
  /** The pins the fake board shows per signal channel name; the layout check reports them. */
  const boardPins: Record<string, Array<{ lamp: string; pin: number }>> = {
    'Cedar Hill East': [{ lamp: 'stop', pin: 3 }, { lamp: 'clear', pin: 1 }],
    'Cedar Hill West': [{ lamp: 'stop', pin: 2 }, { lamp: 'clear', pin: 4 }],
  };
  let refresh: MismatchRefreshOrchestrator;

  beforeEach(() => {
    channelsStore.reset();
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
    configChangesStore.clearAllDrafts();
    facilityDiagramsStore.reset();
    cancelBlockSignalsEditor();
    invoke.mockReset();
  });

  afterEach(() => {
    refresh.stop();
    mismatchesStore.reset();
    layoutStore.reset();
  });

  async function setup(movements: 'oneDirection' | 'bothDirections') {
    seedSavedBlockSignals('searchlightTwoLed', movements);
    seedSignalNodeTree();
    mockIpc(invoke, {
      ...removalIpc(),
      get_layout_mismatches: () => ({
        mismatches: [],
        unchecked: [],
        pinClashes: [],
        signalBoardPins: Object.fromEntries(channelsStore.channels
          .filter((c) => c.role === 'signal-indication')
          .map((c) => [c.id, boardPins[c.name]])),
      }),
    });
    await renderRailroadPanel();
    render(SaveControls, { props: { toolbar: true } });
    layoutStore.setActiveContext({ layoutId: 'L', rootPath: '', mode: 'legacy_file', pendingChangeCount: 0 });
    refresh = new MismatchRefreshOrchestrator({
      push: syncLayoutDraftsToBackend,
      getLayoutMismatches,
      getManagedFields: async () => ({ owners: [] }),
      listenLayoutStateChanged: async () => () => {},
    });
    await refresh.start();
  }

  const card = () => screen.getByTestId('facility-card');
  const row = (name: string) => within(screen.getByRole('table')).queryByText(name)?.closest('tr') ?? null;
  const signalChannels = () => channelsStore.channels
    .filter((c) => c.role === 'signal-indication')
    .map((c) => [c.name, c.id]);
  const lastCompose = () => {
    const composes = invoke.mock.calls.filter(([command]) => command === 'compose_block_signals');
    return (composes[composes.length - 1][1] as { request: ComposeBlockSignalsRequest }).request;
  };
  async function editOnBlocks() {
    await fireEvent.click(within(card()).getByRole('button', { name: 'Edit facility' }));
    return screen.findByRole('dialog', { name: /edit automatic block signals/i });
  }
  async function toWiring(editor: HTMLElement) {
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Aspects' }));
    await fireEvent.click(await within(editor).findByRole('button', { name: 'Next: Appearance' }));
    await fireEvent.click(within(editor).getByRole('button', { name: 'Next: Wiring' }));
  }
  async function done(editor: HTMLElement) {
    const button = within(editor).getByRole('button', { name: 'Done' });
    await waitFor(() => expect(button).toBeEnabled());
    await fireEvent.click(button);
    await waitFor(() => expect(editor).not.toBeInTheDocument());
  }
  async function discard() {
    const toolbar = screen.getByRole('group', { name: 'Configuration save controls' });
    await fireEvent.click(within(toolbar).getByRole('button', { name: 'Discard pending changes' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Revert' }));
  }

  it('adds the second direction with only the new signal to wire, and Discard restores one direction', { timeout: 20000 }, async () => {
    await setup('oneDirection');
    const editor = await editOnBlocks();
    await fireEvent.click(within(editor).getByRole('radio', { name: /both directions/i }));
    await toWiring(editor);

    // the saved signal is still wired as it was; only the new one has nothing chosen
    const grid = await within(editor).findByRole('group', { name: 'Pins on 02.01.57.00.00.01' });
    expect(within(grid).getByRole('button', { name: 'H1-R: This signal' })).toBeInTheDocument();
    expect(within(grid).getByRole('button', { name: '#1 H1-G: This signal' })).toBeInTheDocument();
    expect(within(editor).getByRole('button', { name: 'Done' })).toBeDisabled();
    await fireEvent.click(within(editor).getByRole('button', { name: /Next unwired signal/ }));
    expect(within(editor).getByRole('heading', { name: 'Cedar Hill West' })).toBeInTheDocument();
    await chooseWiringNode(editor);
    const westGrid = await within(editor).findByRole('group', { name: 'Pins on 02.01.57.00.00.01' });
    await fireEvent.click(within(westGrid).getByRole('button', { name: '#2 H2-R: Free' }));
    await fireEvent.click(within(westGrid).getByRole('button', { name: '#4 H2-G: Free' }));
    await done(editor);

    expect(lastCompose().wiring.map((w) => w.pins)).toEqual([{ stop: 3, clear: 1 }, { stop: 2, clear: 4 }]);
    expect(signalChannels()).toEqual([['Cedar Hill East', SAVED_SIGNAL_CHANNEL_ID], ['Cedar Hill West', expect.any(String)]]);
    await waitFor(() => expect(row('Cedar Hill West')).toHaveTextContent('#2 / #4'));
    expect(row('Cedar Hill East')).toHaveTextContent('#3 / #1');
    expect(card()).toHaveTextContent('Cedar Hill East');
    expect(card()).toHaveTextContent('Cedar Hill West');
    // facility edits: the record and the board's Logic placement
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ facilities: 2, channels: 1 });

    await discard();
    await waitFor(() => expect(row('Cedar Hill West')).toBeNull());
    expect(card()).not.toHaveTextContent('Cedar Hill West');
    expect(signalChannels()).toEqual([['Cedar Hill East', SAVED_SIGNAL_CHANNEL_ID]]);
    expect(facilitiesStore.facilities[0].blockSignals).toMatchObject({ movements: 'oneDirection' });
    expect(effectiveNodeStore.isDirty).toBe(false);
  });

  it('returns to one direction removing only the against-list signal, and removing the facility removes the rest', { timeout: 20000 }, async () => {
    await setup('bothDirections');
    await waitFor(() => expect(row('Cedar Hill West')).toHaveTextContent('#2 / #4'));

    const editor = await editOnBlocks();
    await fireEvent.click(within(editor).getByRole('radio', { name: /one direction/i }));
    await toWiring(editor);
    // within one edit, both directions again brings back the second signal as it was wired
    await fireEvent.click(within(editor).getByRole('button', { name: /^1?\s*Blocks/ }));
    await fireEvent.click(within(editor).getByRole('radio', { name: /both directions/i }));
    await toWiring(editor);
    await waitFor(() => expect(within(editor).getByRole('button', { name: 'Done' })).toBeEnabled());
    expect(lastCompose().wiring.map((w) => w.pins)).toEqual([{ stop: 3, clear: 1 }, { stop: 2, clear: 4 }]);

    await fireEvent.click(within(editor).getByRole('button', { name: /^1?\s*Blocks/ }));
    await fireEvent.click(within(editor).getByRole('radio', { name: /one direction/i }));
    await toWiring(editor);
    await done(editor);

    expect(lastCompose().wiring.map((w) => w.pins)).toEqual([{ stop: 3, clear: 1 }]);
    expect(signalChannels()).toEqual([['Cedar Hill East', SAVED_SIGNAL_CHANNEL_ID]]);
    expect(row('Cedar Hill West')).toBeNull();
    expect(row('Cedar Hill East')).toHaveTextContent('#3 / #1');
    expect(card()).not.toHaveTextContent('Cedar Hill West');
    // facility edits: the record and the board's Logic placement
    expect(effectiveNodeStore.dirtyBreakdown).toMatchObject({ facilities: 2, channels: 1 });

    await fireEvent.click(within(card()).getByRole('button', { name: 'Delete facility' }));
    const dialog = await screen.findByRole('alertdialog', { name: `Remove ${SAVED_FACILITY_NAME}?` });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Remove' }));
    await waitFor(() => expect(screen.queryByTestId('facility-card')).not.toBeInTheDocument());
    expect(signalChannels()).toEqual([]);

    await discard();
    await waitFor(() => expect(row('Cedar Hill West')).toHaveTextContent('#2 / #4'));
    expect(signalChannels().map(([, id]) => id)).toEqual([SAVED_SIGNAL_CHANNEL_ID, SAVED_AGAINST_CHANNEL_ID]);
    expect(effectiveNodeStore.isDirty).toBe(false);
  });
});
