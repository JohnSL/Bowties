import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConfigNode, NodeConfigTree } from '$lib/types/nodeTree';

const { focusConfigFieldMock } = vi.hoisted(() => ({ focusConfigFieldMock: vi.fn() }));
vi.mock('$lib/stores/configFocus.svelte', () => ({
  configFocusStore: { focusConfigField: focusConfigFieldMock },
}));
import { fireEvent, render, screen, within } from '@testing-library/svelte';
import BlockSignalsEditor from './BlockSignalsEditor.svelte';
import WiringStep from './WiringStep.svelte';
import { LAMP_SETS, fakeView, previewWith, spyActions } from './editorTestSupport';
import type { SignalOutputHost } from '$lib/api/signaling';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import type { DiscoveredNode } from '$lib/api/tauri';
import { nodeInfoStore } from '$lib/stores/nodeInfo';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import { effectiveLayoutStore } from '$lib/layout';
import type { FieldRoleDto, MismatchDto } from '$lib/api/reread';

const NODE_A = '020157100997';
const NODE_B = '020157100A01';

function snipNode(userName: string): DiscoveredNode {
  return {
    snip_data: { user_name: userName, model: 'Signal-LCC', manufacturer: 'RR-CirKits, Inc.' },
  } as unknown as DiscoveredNode;
}

beforeEach(() => {
  nodeInfoStore.set(new Map([[NODE_A, snipNode('Yard Signals')], [NODE_B, snipNode('Depot Signals')]]));
});
afterEach(() => nodeInfoStore.set(new Map()));

const STYLES = ['two-driver-rg-signal'];

const HOSTS: SignalOutputHost[] = [
  {
    nodeKey: NODE_A, nodeName: 'Signal-LCC · 02.01.57.10.09.97', styles: STYLES, evidence: 'complete',
    outputs: [
      { ordinal: 1, label: '#1 H1-R', owner: null },
      { ordinal: 2, label: '#2 H1-G', owner: null },
      { ordinal: 3, label: '#3 H2-R', owner: 'Mast 2', claimants: [{ kind: 'mast', mast: 2, facility: { facilityId: 'fac-1', name: 'Mill Signals' }, partId: 'sig-9' }] },
      { ordinal: 4, label: '#4 H2-L', owner: 'Mast 3', claimants: [{ kind: 'mast', mast: 3 }] },
      { ordinal: 5, label: '#5 H3-G', owner: 'Mast 3', claimants: [{ kind: 'mast', mast: 3 }] },
      { ordinal: 6, label: '#6 H3-Y', owner: 'Direct lamp 1', claimants: [{ kind: 'directLamp', row: 1 }] },
    ],
  },
  { nodeKey: NODE_B, nodeName: 'Signal-LCC · 02.01.57.10.0A.01', styles: STYLES, evidence: 'complete', outputs: [] },
];

function ownerTree(mast3Description = ''): NodeConfigTree {
  const group = (name: string, i: number, seg: number) => ({
    kind: 'group' as const, name, description: null, instance: i, instanceLabel: `${name} ${i}`,
    replicationOf: name, replicationCount: 4, path: [`seg:${seg}`, `elem:0#${i}`], displayName: null,
    children: name === 'Mast' && i === 3
      ? [{ kind: 'leaf', name: 'Mast Description', description: null, elementType: 'string', path: [], value: { type: 'string', value: mast3Description } } as unknown as ConfigNode]
      : [],
  });
  const segment = (name: string, seg: number, children: NodeConfigTree['segments'][number]['children']) => ({
    name, description: null, origin: 0, space: 1, children, seg,
  });
  return {
    nodeId: NODE_A, identity: null,
    segments: [
      segment('Rule to Aspect', 0, [1, 2, 3, 4].map((i) => group('Mast', i, 0))),
      segment('Direct Lamp Control', 1, [1, 2].map((i) => group('Lamp', i, 1))),
    ],
  } as unknown as NodeConfigTree;
}

function show(extra = {}, nodeTree: ((nodeKey: string) => NodeConfigTree | undefined) | undefined = undefined) {
  const actions = spyActions();
  const view = fakeView({ step: 'wiring', outputHosts: HOSTS, ...extra });
  render(WiringStep, { props: { view, actions, nodeTree } });
  return actions;
}

const chosen = (nodeKey: string, red: number | null, green: number | null) => () => ({ nodeKey, pins: { stop: red, approach: null, clear: green } });

describe('WiringStep center lamp', () => {
  it.each(Object.keys(LAMP_SETS) as Array<keyof typeof LAMP_SETS>)('explains the wired center lamp only for a position light (%s)', (signalType) => {
    show({ settings: { ...fakeView().settings, signalType }, lamps: LAMP_SETS[signalType].lamps, lampSet: LAMP_SETS[signalType] });
    const note = screen.queryByText('The center lamp is wired to stay lit and does not use a pin.');
    if (signalType === 'positionLight') expect(note).toBeInTheDocument();
    else expect(note).not.toBeInTheDocument();
  });
});

describe('WiringStep attention', () => {
  const second = { ...previewWith().signals[0], signalId: 'sig-2', name: 'Cedar Hill West' };

  it('shows the count to resolve under the signal in the diagram, with the aria label ending "; N to resolve"', () => {
    show({ preview: previewWith([previewWith().signals[0], second]), wiringAttentionCounts: { 'sig-2': 1 } });
    expect(screen.getByText('1 to resolve')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Configure Cedar Hill West; .*; 1 to resolve$/ })).toBeInTheDocument();
  });

  it('shows how many signals are wired and selects the next one needing attention', async () => {
    const next = vi.fn((from: string | null) => (from === 'sig-1' ? 'sig-2' : null));
    show({
      preview: previewWith([previewWith().signals[0], second]),
      signalCount: 2, wiredCount: 1, nextAttentionSignalId: next,
      wiringAttentionCounts: { 'sig-2': 3 },
    });
    expect(screen.getByText('1 of 2 signals wired')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: /Next unwired signal/ }));
    expect(screen.getByRole('heading', { name: 'Cedar Hill West' })).toBeInTheDocument();
  });

  it('disables the next button when no other signal needs attention', () => {
    show();
    expect(screen.getByRole('button', { name: /Next unwired signal/ })).toBeDisabled();
  });

  it('lists what the selected signal is missing, and facility-level issues, in the attention box', () => {
    show({
      wiringAttentionFor: () => [{ kind: 'missing', what: 'signalLcc' }],
      facilityWiringIssues: [{ code: 'unsupportedEnds', signalId: null, nodeKey: null, detail: 'x' }],
    });
    const items = within(screen.getByRole('region', { name: 'Lamps' })).getAllByRole('alert');
    expect(items[0]).toHaveTextContent(/choose a signal lcc/i);
    expect(items[1]).toHaveTextContent(/does not build signals for these track ends/i);
  });
});

describe('WiringStep', () => {
  it('lets the user pick the Signal LCC the selected signal runs on', async () => {
    const actions = show();
    expect(screen.getByRole('heading', { name: 'Cedar Hill East' })).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: /Runs on/ }));
    const dialog = screen.getByRole('dialog', { name: 'Choose a Signal LCC' });
    expect(within(dialog).getAllByRole('radio').map((r) => r.getAttribute('value'))).toEqual([NODE_B, NODE_A]);
    await fireEvent.click(within(dialog).getByRole('radio', { name: /Yard Signals/ }));
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Confirm' }));
    expect(actions.chooseWiringNode).toHaveBeenCalledWith('sig-1', NODE_A);
    expect(screen.queryByRole('dialog', { name: 'Choose a Signal LCC' })).not.toBeInTheDocument();
  });

  it('shows the chosen node\'s pins as Free, This signal or used by its owner and emits red and green choices', async () => {
    const actions = show({ wiringFor: chosen(NODE_A, 1, null) });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    expect(within(grid).getByRole('button', { name: /#1 H1-R.*This signal/ })).toBeEnabled();
    expect(within(grid).getByRole('button', { name: '#3 H2-R: Used by Mill Signals' })).toBeDisabled();
    expect(within(grid).getByRole('button', { name: '#4 H2-L: Outside Bowties · Mast 3. Show details' })).toBeEnabled();
    expect(within(grid).getByRole('button', { name: /#3 H2-R/ })).toHaveTextContent('Mill Signals');
    expect(within(grid).getByRole('button', { name: /#4 H2-L/ })).toHaveTextContent('Outside Bowties · Mast 3');
    expect(document.body.textContent).not.toContain('Taken');

    expect(screen.getByRole('button', { name: 'Red lamp: #1 H1-R' })).toHaveAttribute('aria-pressed', 'false');
    expect(screen.getByRole('button', { name: 'Green lamp: No pin' })).toHaveAttribute('aria-pressed', 'true');

    // the red lamp is placed, so the green lamp is selected next
    await fireEvent.click(within(grid).getByRole('button', { name: /#2 H1-G.*Free/ }));
    expect(actions.placeLamp).toHaveBeenCalledWith('sig-1', 'clear', 2);
    expect(actions.placeLamp).toHaveBeenCalledTimes(1);

    await fireEvent.click(screen.getByRole('button', { name: /Red lamp/ }));
    expect(screen.getByRole('button', { name: /Red lamp/ })).toHaveAttribute('aria-pressed', 'true');
    await fireEvent.click(within(grid).getByRole('button', { name: /#2 H1-G.*Free/ }));
    expect(actions.placeLamp).toHaveBeenLastCalledWith('sig-1', 'stop', 2);
  });

  it('lays the pins out one row per header with a who line, selected-lamp and this-signal styling, and a legend', () => {
    show({ wiringFor: chosen(NODE_A, 1, 2) });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    expect(within(grid).getAllByText(/^H[123]$/).map((h) => h.textContent)).toEqual(['H1', 'H2', 'H3']);
    expect(within(grid).queryByRole('button', { name: /^H1$/ })).not.toBeInTheDocument();
    const pin = (re: RegExp) => within(grid).getByRole('button', { name: re });
    expect(pin(/#1 H1-R/)).toHaveTextContent('H1-R');
    expect(pin(/#1 H1-R/)).toHaveTextContent('Red');
    expect(pin(/#1 H1-R/)).toHaveClass('selected');
    expect(pin(/#2 H1-G/)).toHaveTextContent('Green');
    expect(pin(/#2 H1-G/)).toHaveClass('mine');
    expect(pin(/#2 H1-G/)).not.toHaveClass('selected');
    expect(pin(/#3 H2-R/)).toHaveClass('facility');
    expect(pin(/#3 H2-R/)).toHaveTextContent('Mill Signals');
    expect(pin(/#4 H2-L/)).toHaveClass('outside');
    expect(pin(/#4 H2-L/)).toHaveTextContent('Mast 3');
    const key = screen.getByText('Selected lamp').parentElement!;
    expect(key.textContent).toMatch(/Selected lamp.*Selected · in conflict.*Another lamp of this signal.*Used by another signal in this facility.*Used by another facility.*Used outside Bowties.*Free/);
    expect(key.textContent).not.toContain('Assigned twice');
  });

  it('labels every pin with its number and says who holds it, and opens a details card for an outside owner', async () => {
    focusConfigFieldMock.mockClear();
    show({ wiringFor: chosen(NODE_A, null, null) }, (key) => (key === NODE_A ? ownerTree('Cedar Hill East') : undefined));
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    expect(within(grid).getByRole('button', { name: /#1 H1-R: Free/ })).toHaveTextContent(/^#1 H1-R\s*Free$/);
    expect(within(grid).getByRole('button', { name: /#4 H2-L/ })).toHaveTextContent(/^#4 H2-L\s*Outside Bowties · Mast 3$/);
    expect(screen.queryByRole('region', { name: /not managed by Bowties/ })).not.toBeInTheDocument();

    await fireEvent.click(within(grid).getByRole('button', { name: /#4 H2-L/ }));
    const card = screen.getByRole('region', { name: 'Mast 3, not managed by Bowties' });
    expect(within(card).getByRole('heading', { name: /Mast 3/ })).toHaveTextContent('Not managed by Bowties');
    expect(card).toHaveTextContent('Description: "Cedar Hill East"');
    expect(card).toHaveTextContent('Rule to Aspect · drives #4 H2-L, #5 H3-G');
    expect(card).toHaveTextContent('Configured on Yard Signals outside Bowties, for example by hand, by another tool, or in earlier testing.');
    expect(within(grid).getByRole('button', { name: /#4 H2-L/ })).toHaveClass('inspected');
    expect(within(grid).getByRole('button', { name: /#5 H3-G/ })).toHaveClass('inspected');
    expect(within(grid).getByRole('button', { name: /#6 H3-Y/ })).not.toHaveClass('inspected');
    expect(within(card).getByRole('button', { name: 'Release and use…' })).toBeEnabled();
    expect(card).not.toHaveTextContent(/Aspects set by Logic/);

    await fireEvent.click(within(card).getByRole('button', { name: 'Show Mast 3 in Configuration' }));
    expect(focusConfigFieldMock).toHaveBeenCalledWith(NODE_A, ['seg:0', 'elem:0#3']);

    expect(within(card).queryByRole('button', { name: 'Close' })).not.toBeInTheDocument();
    await fireEvent.click(within(card).getByRole('button', { name: 'Close Mast 3 details' }));
    expect(screen.queryByRole('region', { name: /not managed by Bowties/ })).not.toBeInTheDocument();
    expect(within(grid).getByRole('button', { name: /#4 H2-L/ })).toHaveFocus();
  });

  it('closes the details card with Escape without letting the key reach the editor dialog', async () => {
    show({ wiringFor: chosen(NODE_A, null, null) });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    await fireEvent.click(within(grid).getByRole('button', { name: /#4 H2-L/ }));
    const card = screen.getByRole('region', { name: 'Mast 3, not managed by Bowties' });
    const reachedWindow = vi.fn();
    window.addEventListener('keydown', reachedWindow);
    await fireEvent.keyDown(within(card).getByRole('button', { name: 'Close Mast 3 details' }), { key: 'Escape' });
    window.removeEventListener('keydown', reachedWindow);
    expect(screen.queryByRole('region', { name: /not managed by Bowties/ })).not.toBeInTheDocument();
    expect(reachedWindow).not.toHaveBeenCalled();
    expect(within(grid).getByRole('button', { name: /#4 H2-L/ })).toHaveFocus();
  });

  it('says there is no description, omits Show in Configuration without a node tree, and closes when the owner goes away', async () => {
    show({ wiringFor: chosen(NODE_A, null, null) });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    await fireEvent.click(within(grid).getByRole('button', { name: /#6 H3-Y/ }));
    const card = screen.getByRole('region', { name: 'Direct lamp 1, not managed by Bowties' });
    expect(card).toHaveTextContent('No description.');
    expect(within(card).queryByRole('button', { name: /in Configuration/ })).not.toBeInTheDocument();
    await fireEvent.click(within(grid).getByRole('button', { name: /#6 H3-Y/ }));
    expect(screen.queryByRole('region', { name: /not managed by Bowties/ })).not.toBeInTheDocument();
  });

  it('shows the signal as a head card of lamp buttons, keeps Customize lamps disabled and has no Blink or Show', () => {
    show({ wiringFor: chosen(NODE_A, 1, null) });
    const lamps = screen.getByRole('region', { name: 'Lamps' });
    expect(within(lamps).getByRole('heading', { name: 'Head 1 · Searchlight, two LEDs' })).toBeInTheDocument();
    expect(within(lamps).getAllByRole('button').map((b) => b.getAttribute('aria-label'))).toEqual(['Red lamp: #1 H1-R', 'Green lamp: No pin']);
    expect(within(lamps).getByText('No pin')).toHaveClass('none');
    expect(screen.queryByRole('radio', { name: /lamp/i })).not.toBeInTheDocument();
    expect(screen.getByRole('checkbox', { name: 'Customize lamps' })).toBeDisabled();
    expect(screen.queryByRole('button', { name: 'Blink' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Show' })).not.toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/later release/i);
  });

  it('lists blocking issues for the signal and its node in readable words, each as an alert in the lamp pane', () => {
    show({
      wiringFor: chosen(NODE_A, 1, 2),
      wiringAttentionFor: () => [
        { kind: 'issue', issue: { code: 'noFreeMast', signalId: 'sig-1', nodeKey: NODE_A, detail: 'x' } },
        { kind: 'issue', issue: { code: 'outputInUse', signalId: 'sig-1', nodeKey: NODE_A, detail: 'x' } },
        { kind: 'issue', issue: { code: 'occupancyEventsMissing', signalId: 'sig-1', nodeKey: NODE_A, detail: 'x' } },
      ],
    });
    const items = within(screen.getByRole('region', { name: 'Lamps' })).getAllByRole('alert').map((alert) => alert.textContent);
    expect(items).toHaveLength(3);
    expect(items[0]).toMatch(/no free mast/i);
    expect(items[1]).toMatch(/pin.*already (used|in use)/i);
    expect(items[2]).toMatch(/occupancy events/i);
  });

  it('names the pin and its owner when a chosen pin is in use', () => {
    show({
      wiringFor: chosen(NODE_A, 4, 2),
      wiringAttentionFor: () => [{
        kind: 'issue',
        issue: {
          code: 'outputInUse', signalId: 'sig-1', nodeKey: NODE_A, detail: 'x',
          bindingIssue: { kind: 'signalOutputConflict', signalId: 'sig-1', nodeKey: NODE_A, output: 4, owner: 'Mast 3' },
        },
      }],
    });
    const attention = screen.getByRole('region', { name: 'Lamps' });
    expect(within(attention).getByRole('alert')).toHaveTextContent('#4 H2-L is used by Outside Bowties · Mast 3.');
  });

  it('has Done disabled until the store allows finishing, then emits finish', async () => {
    const actions = spyActions();
    const { rerender } = render(BlockSignalsEditor, { props: { view: fakeView({ step: 'wiring', outputHosts: HOSTS }), actions, detectedBlocks: [] } });
    expect(screen.getByRole('button', { name: 'Done' })).toBeDisabled();
    await rerender({ view: fakeView({ step: 'wiring', outputHosts: HOSTS, canFinish: true }), actions, detectedBlocks: [] });
    await fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(actions.finish).toHaveBeenCalled();
  });
  it('lists Signal LCC nodes by display name with model and address underneath, sorted by name', async () => {
    show();
    await fireEvent.click(screen.getByRole('button', { name: /Runs on/ }));
    const dialog = screen.getByRole('dialog', { name: 'Choose a Signal LCC' });
    const rows = within(dialog).getAllByRole('radio').map((r) => r.closest('label')?.textContent?.replace(/\s+/g, ' ').trim());
    expect(rows).toEqual([
      'Depot Signals Signal-LCC · 02.01.57.10.0A.01',
      'Yard Signals Signal-LCC · 02.01.57.10.09.97',
    ]);
  });

  it('shows the chosen node on the Runs on button as display name over model and address', () => {
    show({ wiringFor: chosen(NODE_A, null, null) });
    const field = screen.getByRole('button', { name: /Runs on/ });
    expect(field.textContent?.replace(/\s+/g, ' ')).toContain('Yard Signals Signal-LCC · 02.01.57.10.09.97');
  });

  it('explains why the pins cannot be shown when the chosen node evidence is invalid', () => {
    const invalid: SignalOutputHost = {
      ...HOSTS[0], evidence: 'invalid', outputs: [],
      evidenceDetail: 'Output 3 is claimed by both Mast 1 and Mast 2.',
    };
    show({ outputHosts: [invalid, HOSTS[1]], wiringFor: chosen(NODE_A, null, null) });
    const panel = screen.getByRole('region', { name: 'Pins' });
    expect(panel).toHaveTextContent(
      "This Signal LCC's pins can't be used until its configuration is fixed: Output 3 is claimed by both Mast 1 and Mast 2.",
    );
    expect(within(panel).queryByRole('group')).not.toBeInTheDocument();
  });

  it('explains when the chosen node configuration has not been read yet', () => {
    const unavailable: SignalOutputHost = { ...HOSTS[0], evidence: 'unavailable', outputs: [] };
    show({ outputHosts: [unavailable, HOSTS[1]], wiringFor: chosen(NODE_A, null, null) });
    expect(screen.getByRole('region', { name: 'Pins' })).toHaveTextContent(
      "This Signal LCC's configuration hasn't been read yet, so its pins can't be shown.",
    );
  });

  it('treats pins of the facility being edited as free', async () => {
    const actions = show({ facilityId: 'fac-1', wiringFor: chosen(NODE_A, null, null) });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    const own = within(grid).getByRole('button', { name: /#3 H2-R: Free/ });
    expect(own).toBeEnabled();
    expect(own).toHaveTextContent(/^#3 H2-R\s*Free$/);
    await fireEvent.click(own);
    expect(actions.placeLamp).toHaveBeenCalledWith('sig-1', 'stop', 3);
  });

  it('names the signal of this facility that uses a pin\'s mast, and the pin stays choosable', async () => {
    facilitiesStore.hydrateBaseline([{
      facilityId: 'fac-1', templateId: 'automatic-block-signals', name: 'Mill Signals', slotBindings: {},
      blockSignals: { signals: [{ signalId: 'sig-9', name: 'Mill East', resources: { nodeKey: NODE_A, mast: 2, trackCircuits: [] } }] },
    } as never]);
    const actions = show({ facilityId: 'fac-1', wiringFor: chosen(NODE_A, null, null) });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    const own = within(grid).getByRole('button', { name: '#3 H2-R: Mill East, until Done (this facility)' });
    expect(own).toBeEnabled();
    expect(own).toHaveTextContent(/^#3 H2-R\s*Mill East, until Done$/);
    await fireEvent.click(own);
    expect(actions.placeLamp).toHaveBeenCalledWith('sig-1', 'stop', 3);
    facilitiesStore.reset();
  });
  it('names an own mast by its signal beside the other claimants of a contested pin', () => {
    facilitiesStore.hydrateBaseline([{
      facilityId: 'fac-1', templateId: 'automatic-block-signals', name: 'Mill Signals', slotBindings: {},
      blockSignals: { signals: [{ signalId: 'sig-9', name: 'Mill East', resources: { nodeKey: NODE_A, mast: 2, trackCircuits: [] } }] },
    } as never]);
    const contested: SignalOutputHost[] = [{
      ...HOSTS[0],
      outputs: [{
        ordinal: 3, label: '#3 H2-R', owner: 'Mast 2',
        claimants: [
          { kind: 'mast', mast: 2, facility: { facilityId: 'fac-1', name: 'Mill Signals' }, partId: 'sig-9' },
          { kind: 'directLamp', row: 1, facility: { facilityId: 'pnl-1', name: 'Test Panel' } },
        ],
      }],
    }];
    show({ facilityId: 'fac-1', outputHosts: contested, wiringFor: chosen(NODE_A, null, null) });

    const pin = within(screen.getByRole('group', { name: 'Pins on Yard Signals' })).getByRole('button', { name: /#3 H2-R/ });
    expect(pin).toHaveAccessibleName('#3 H2-R: Used by Test Panel and Mill East, until Done');
    expect(pin).toHaveTextContent(/^#3 H2-R\s*Test Panel and Mill East, until Done$/);
    facilitiesStore.reset();
  });

  it('names an own mast by its signal when another claimant is listed first on a contested pin', () => {
    facilitiesStore.hydrateBaseline([{
      facilityId: 'fac-1', templateId: 'automatic-block-signals', name: 'Mill Signals', slotBindings: {},
      blockSignals: { signals: [{ signalId: 'sig-9', name: 'Mill East', resources: { nodeKey: NODE_A, mast: 2, trackCircuits: [] } }] },
    } as never]);
    const contested: SignalOutputHost[] = [{
      ...HOSTS[0],
      outputs: [{
        ordinal: 3, label: '#3 H2-R', owner: 'Direct lamp 1',
        claimants: [
          { kind: 'directLamp', row: 1, facility: { facilityId: 'pnl-1', name: 'Test Panel' } },
          { kind: 'mast', mast: 2, facility: { facilityId: 'fac-1', name: 'Mill Signals' }, partId: 'sig-9' },
        ],
      }],
    }];
    show({ facilityId: 'fac-1', outputHosts: contested, wiringFor: chosen(NODE_A, null, null) });

    const pin = within(screen.getByRole('group', { name: 'Pins on Yard Signals' })).getByRole('button', { name: /#3 H2-R/ });
    expect(pin).toHaveAccessibleName('#3 H2-R: Used by Test Panel and Mill East, until Done');
    expect(pin).toHaveTextContent(/^#3 H2-R\s*Test Panel and Mill East, until Done$/);
    facilitiesStore.reset();
  });
  it('sends the selected lamp and an assigned pin so the store can clear or swap it', async () => {
    const actions = show({ wiringFor: chosen(NODE_A, 1, 2) });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    await fireEvent.click(within(grid).getByRole('button', { name: /#1 H1-R.*This signal/ }));
    expect(actions.placeLamp).toHaveBeenLastCalledWith('sig-1', 'stop', 1);
    const other = within(grid).getByRole('button', { name: /#2 H1-G.*This signal/ });
    expect(other).toBeEnabled();
    await fireEvent.click(other);
    expect(actions.placeLamp).toHaveBeenLastCalledWith('sig-1', 'stop', 2);
  });

  it('shows a pin another signal in this edit holds as used by that signal, and not choosable', async () => {
    const holder = { signalId: 'sig-0', name: 'Signal 1', lamp: 'stop' as const };
    const actions = show({
      facilityId: 'fac-1',
      wiringFor: chosen(NODE_A, null, null),
      pinHolder: (_signal: string, node: string, output: number) => (node === NODE_A && output === 3 ? holder : null),
    });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    const pin = within(grid).getByRole('button', { name: '#3 H2-R: Used by Signal 1 · Red' });
    expect(pin).toBeDisabled();
    expect(pin).toHaveClass('sibling');
    expect(pin).toHaveTextContent(/^#3 H2-R\s*Signal 1 · Red$/);
    await fireEvent.click(pin);
    expect(actions.placeLamp).not.toHaveBeenCalled();
    expect(screen.getByRole('region', { name: 'Pins' })).toHaveTextContent('Used by another signal in this facility');
  });

  it('keeps pins of other facilities disabled', () => {
    show({ facilityId: 'fac-other', wiringFor: chosen(NODE_A, null, null) });
    expect(screen.getByRole('button', { name: '#3 H2-R: Used by Mill Signals' })).toBeDisabled();
  });

  describe('releasing a pin used outside Bowties', () => {
    const OWNERS = [{ nodeKey: NODE_A, owner: 'Mast 3', matchedLogic: [2, 4], keptLogic: [4] }];
    const showWithOwners = () => show({
      wiringFor: chosen(NODE_A, null, null),
      preview: { ...previewWith(), outsideOwners: OWNERS },
    });
    const openCard = async (pin: RegExp) => {
      const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
      await fireEvent.click(within(grid).getByRole('button', { name: pin }));
      return { grid, card: screen.getByRole('region', { name: /not managed by Bowties/ }) };
    };

    it('shows the Logic that set aspects of a mast and confirms the release in the card', async () => {
      const actions = showWithOwners();
      const { card } = await openCard(/#5 H3-G/);
      expect(card).toHaveTextContent('Aspects set by Logic 2, Logic 4');
      await fireEvent.click(within(card).getByRole('button', { name: 'Release and use…' }));
      expect(card).toHaveTextContent('Release Mast 3? All 2 of its pins (#4 H2-L, #5 H3-G) become free, and Mast 3, Logic 2 are reset when you save. Discard undoes it.');
      expect(card).toHaveTextContent("Logic 4 also sends other events, so it is kept; only its actions that set Mast 3's aspects are disconnected.");
      expect(card).toHaveTextContent('Other boards or JMRI may still send events to Mast 3.');
      expect(within(card).queryByRole('button', { name: 'Release and use…' })).not.toBeInTheDocument();

      await fireEvent.click(within(card).getByRole('button', { name: 'Cancel' }));
      expect(within(card).getByRole('button', { name: 'Release and use…' })).toHaveFocus();
      expect(card).not.toHaveTextContent('Release Mast 3?');
      expect(actions.releaseAndPlaceOutput).not.toHaveBeenCalled();

      await fireEvent.click(within(card).getByRole('button', { name: 'Release and use…' }));
      await fireEvent.click(within(card).getByRole('button', { name: 'Release and put Red on #5 H3-G' }));
      expect(actions.releaseAndPlaceOutput).toHaveBeenCalledWith('sig-1', 'stop', { nodeKey: NODE_A, owner: 'Mast 3' }, 5);
    });

    it('places the selected lamp and names just the row for a Direct Lamp row', async () => {
      const actions = showWithOwners();
      await fireEvent.click(screen.getByRole('button', { name: /Green lamp/ }));
      const { card } = await openCard(/#6 H3-Y/);
      expect(card).toHaveTextContent('Direct Lamp Control row · drives #6 H3-Y');
      expect(card).not.toHaveTextContent('Aspects set by');
      await fireEvent.click(within(card).getByRole('button', { name: 'Release and use…' }));
      expect(card).toHaveTextContent('Release Direct lamp 1? Its pin (#6 H3-Y) becomes free, and Direct lamp 1 is reset when you save. Discard undoes it.');
      expect(card).not.toHaveTextContent('JMRI');
      await fireEvent.click(within(card).getByRole('button', { name: 'Release and put Green on #6 H3-Y' }));
      expect(actions.releaseAndPlaceOutput).toHaveBeenCalledWith('sig-1', 'clear', { nodeKey: NODE_A, owner: 'Direct lamp 1' }, 6);
    });

    it('closes only the card with Escape or ×, from the confirmation too', async () => {
      showWithOwners();
      const { card } = await openCard(/#4 H2-L/);
      await fireEvent.click(within(card).getByRole('button', { name: 'Release and use…' }));
      await fireEvent.click(within(card).getByRole('button', { name: 'Close Mast 3 details' }));
      expect(screen.queryByRole('region', { name: /not managed by Bowties/ })).not.toBeInTheDocument();
      const again = (await openCard(/#4 H2-L/)).card;
      expect(again).not.toHaveTextContent('Release Mast 3?');
    });

    it('lets a chosen pin held outside Bowties open its owner and release it for that lamp', async () => {
      const actions = show({
        wiringFor: chosen(NODE_A, 4, null),
        preview: { ...previewWith(), outsideOwners: OWNERS },
      });
      const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
      const pin = within(grid).getByRole('button', { name: '#4 H2-L: Red, in conflict: also used by Outside Bowties · Mast 3. Show details' });
      expect(pin).toBeEnabled();
      expect(pin).toHaveTextContent('Red');
      expect(pin).toHaveClass('mineConflict');
      expect(pin).toHaveAttribute('data-owner', 'Mast 3');

      await fireEvent.click(pin);
      const card = screen.getByRole('region', { name: 'Mast 3, not managed by Bowties' });
      await fireEvent.click(within(card).getByRole('button', { name: 'Release and use…' }));
      expect(within(card).queryByRole('button', { name: /Release and put/ })).not.toBeInTheDocument();
      await fireEvent.click(within(card).getByRole('button', { name: 'Release Mast 3' }));
      expect(actions.releaseAndPlaceOutput).toHaveBeenCalledWith('sig-1', 'stop', { nodeKey: NODE_A, owner: 'Mast 3' }, 4);
    });

    it('closes the card when the held chosen pin is clicked again, and leaves other chosen pins seatable', async () => {
      show({ wiringFor: chosen(NODE_A, 4, 1) });
      const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
      expect(within(grid).getByRole('button', { name: /#1 H1-R.*This signal/ })).toBeEnabled();
      const pin = within(grid).getByRole('button', { name: /#4 H2-L: Red, in conflict: also used by Outside Bowties · Mast 3/ });
      await fireEvent.click(pin);
      expect(screen.getByRole('region', { name: /Mast 3, not managed/ })).toBeInTheDocument();
      await fireEvent.click(pin);
      expect(screen.queryByRole('region', { name: /not managed by Bowties/ })).not.toBeInTheDocument();
    });

    it('offers no release on a pin a facility owns', () => {
      showWithOwners();
      expect(screen.getByRole('button', { name: /#3 H2-R: Used by Mill Signals/ })).toBeDisabled();
    });
  });
});

describe('WiringStep lamps follow the board (Spec 022 / S8e)', () => {
  const MIXED = {
    kind: 'mixed' as const,
    issue: {
      kind: 'signalLampMixed' as const, signalId: 'sig-1', lamp: 'stop' as const,
      pins: [{ pin: 1, aspects: ['stop' as const] }, { pin: 2, aspects: ['approach' as const, 'clear' as const] }],
    },
  };

  it('shows every board pin the selected mixed lamp uses as a strong on-board choice, not selected, and marks the lamp', () => {
    show({ wiringFor: chosen(NODE_A, null, null), wiringAttentionFor: () => [MIXED] });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    const first = within(grid).getByRole('button', { name: /#1 H1-R/ });
    const second = within(grid).getByRole('button', { name: /#2 H1-G/ });
    expect(first).toHaveClass('onBoardSelected');
    expect(first).toHaveAccessibleName('#1 H1-R: Red on board in Stop');
    expect(first).toHaveTextContent('Red · Stop');
    expect(second).toHaveClass('onBoardSelected');
    expect(second).toHaveTextContent('Red · Approach and Clear');
    expect(first).not.toHaveClass('selected');
    expect(within(grid).getByRole('button', { name: /#5 H3-G/ })).not.toHaveClass('onBoardSelected');
    expect(screen.getByText('On the board, selected lamp (choose one)')).toBeInTheDocument();
    const red = screen.getByRole('button', { name: /^Red lamp: No pin/ });
    expect(red.querySelector('[data-testid="attention-mark"]')).not.toBeNull();
    expect(screen.getByRole('button', { name: /^Green lamp/ }).querySelector('[data-testid="attention-mark"]')).toBeNull();
  });

  it('shows the mixed lamp\'s board pins in the faint on-board look while the other lamp is selected', async () => {
    show({ wiringFor: chosen(NODE_A, null, null), wiringAttentionFor: () => [MIXED] });
    await fireEvent.click(screen.getByRole('button', { name: /^Green lamp/ }));
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    const first = within(grid).getByRole('button', { name: /#1 H1-R/ });
    expect(first).toHaveClass('onBoard');
    expect(first).not.toHaveClass('onBoardSelected');
    expect(first).toHaveTextContent('Red on board · Stop');
    expect(screen.getByText('On the board (lamp not chosen yet)')).toBeInTheDocument();
  });

  it('shows the mixed message in the selected lamp pane only, as blocking', async () => {
    show({ wiringFor: chosen(NODE_A, null, 2), wiringAttentionFor: () => [MIXED] });
    expect(screen.getByRole('alert')).toHaveTextContent('Red is set to two different pins on the board: #1 H1-R for Stop and #2 H1-G for Approach and Clear. Choose one pin for Red.');
    await fireEvent.click(screen.getByRole('button', { name: /^Green lamp/ }));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it("shows a conflict on any of the selected mixed lamp's pins, and not for the other lamp", async () => {
    const mixedOnClash = {
      kind: 'mixed' as const,
      issue: {
        kind: 'signalLampMixed' as const, signalId: 'sig-1', lamp: 'stop' as const,
        pins: [{ pin: 1, aspects: ['stop' as const] }, { pin: 3, aspects: ['approach' as const, 'clear' as const] }],
      },
    };
    show({ wiringFor: chosen(NODE_A, null, 2), wiringAttentionFor: () => [mixedOnClash] });
    const lamps = screen.getByRole('region', { name: 'Lamps' });
    expect(within(lamps).getByText('#3 H2-R is also used by Mill Signals.')).toBeInTheDocument();
    expect(within(lamps).queryByText(/#1 H1-R is also used/)).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: /^Green lamp/ }));
    expect(within(lamps).queryByText(/is also used by/)).toBeNull();
  });

  it('shows a chosen pin that only something outside Bowties holds as in conflict, and marks the lamp', () => {
    show({ wiringFor: chosen(NODE_A, 4, 2) });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    const pin = within(grid).getByRole('button', { name: /^#4 H2-L/ });
    expect(pin).toHaveClass('conflict');
    expect(pin).toHaveAccessibleName(/^#4 H2-L: Red, in conflict: also used by Outside Bowties · Mast 3/);
    expect(screen.getByRole('button', { name: /^Red lamp: #4 H2-L/ }).querySelector('[data-testid="attention-mark"]')).not.toBeNull();
    expect(screen.getByRole('button', { name: /^Green lamp/ }).querySelector('[data-testid="attention-mark"]')).toBeNull();
  });
});

describe('WiringStep facility warnings at the lamp (Spec 022 / S8c T10)', () => {
  const warned = (role: FieldRoleDto | undefined, offset: string, partId = 'sig-1'): MismatchDto => ({
    nodeKey: NODE_A, path: `p${offset}`, space: 253, offset, elementPath: null,
    kind: 'valueBreaksRule', effectiveValue: '8', rule: { kind: 'fixed', value: '10' },
    owner: { kind: 'facility', facilityId: 'facility-under-edit', name: 'Cedar Hill', partId, ...(role ? { role } : {}) },
    restoreValue: '10', resolutions: ['restore', 'changeSetup', 'leave'], explanations: [],
  });
  const RED = warned({ kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' }, '0x00000010');
  const GREEN = warned({ kind: 'signalLamp', lamp: 'clear', lampIndex: 1, aspect: 'clear' }, '0x00000020');
  const RED_TEXT = /Red lamp · Stop is 8; the saved setting is 10\./;
  const GREEN_TEXT = /Green lamp · Clear is 8; the saved setting is 10\./;
  const edit = (address: number) => ({ nodeKey: NODE_A, space: 253, address, path: 'p', value: { type: 'int' as const, value: 10 } });

  const showEdit = (mismatches: MismatchDto[], extra = {}) => {
    mismatchesStore.replace({ mismatches, unchecked: [], pinClashes: [] }, 1);
    // The saved facility under edit, whose signal type names the lamps in its warnings.
    facilitiesStore.hydrateBaseline([{
      facilityId: 'facility-under-edit', templateId: 'automatic-block-signals', name: 'Cedar Hill', slotBindings: {},
      blockSignals: { settings: { signalType: 'searchlightTwoLed' }, signals: [] },
    } as never]);
    return show({ mode: 'edit', wiringFor: chosen(NODE_A, 1, 2), ...extra });
  };
  afterEach(() => {
    mismatchesStore.reset();
    facilitiesStore.reset();
  });

  it('marks only the lamp that has a warning, by name and not by colour alone', () => {
    showEdit([RED]);
    expect(screen.getByRole('button', { name: 'Red lamp: #1 H1-R, has a warning' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Green lamp: #2 H1-G' })).toBeInTheDocument();
  });

  it("shows the selected lamp's message below, in the editor wording with what Done does, and the other lamp's on selecting it", async () => {
    showEdit([RED, GREEN], { checkEdits: [edit(16)] });
    expect(screen.getByText(/Red lamp · Stop is 8; the saved setting is 10\. Done puts back 10\./)).toBeInTheDocument();
    expect(screen.queryByText(GREEN_TEXT)).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: /^Green lamp/ }));
    expect(screen.getByText(GREEN_TEXT)).toBeInTheDocument();
    expect(screen.queryByText(RED_TEXT)).not.toBeInTheDocument();
  });

  it('shows a warning about the signal but no lamp whenever the signal is selected, and none about another signal', () => {
    showEdit([warned(undefined, '0x00000030'), warned({ kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' }, '0x00000040', 'sig-other')]);
    expect(screen.getByText(/is 8; the saved setting is 10\./)).toBeInTheDocument();
    expect(screen.getAllByText(/the saved setting is 10/)).toHaveLength(1);
    expect(screen.queryByRole('button', { name: /^(Red|Green) lamp.*has a warning/ })).not.toBeInTheDocument();
  });

  it('keeps a mismatch out of the blocking issues, which are what disable Done', () => {
    showEdit([RED]);
    expect(within(screen.getByRole('region', { name: 'Lamps' })).queryByRole('alert')).not.toBeInTheDocument();
  });

  it('marks the warned signal in the diagram and on its heading, not an unwarned one', () => {
    const second = { ...previewWith().signals[0], signalId: 'sig-2', name: 'Cedar Hill West' };
    showEdit([RED], { preview: previewWith([previewWith().signals[0], second]) });
    expect(screen.getByRole('button', { name: /^Configure Cedar Hill East; .*, has a warning$/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^Configure Cedar Hill West; protects [^,]*$/ })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Cedar Hill East, has a warning' })).toBeInTheDocument();
  });

  it('shows no lamp warning while creating a facility', () => {
    mismatchesStore.replace({ mismatches: [RED], unchecked: [], pinClashes: [] }, 1);
    show({ wiringFor: chosen(NODE_A, 1, 2) });
    expect(screen.queryByText(RED_TEXT)).not.toBeInTheDocument();
  });
});

describe("WiringStep pin map: the selected lamp's pin in conflict (Spec 022 / S8c T10)", () => {
  const contested: SignalOutputHost[] = [{
    ...HOSTS[0],
    outputs: [
      { ordinal: 1, label: '#1 H1-R', owner: 'Direct lamp 1', claimants: [{ kind: 'directLamp', row: 1 }, { kind: 'mast', mast: 2, facility: { facilityId: 'fac-1', name: 'Mill Signals' } }] },
      { ordinal: 2, label: '#2 H1-G', owner: null },
    ],
  }];

  it("draws the selected lamp's contested pin in the conflict state naming the other users, with a legend entry", () => {
    show({ outputHosts: contested, wiringFor: chosen(NODE_A, 1, 2) });
    const pin = within(screen.getByRole('group', { name: 'Pins on Yard Signals' })).getByRole('button', { name: /#1 H1-R/ });
    expect(pin).toHaveClass('conflict');
    expect(pin).toHaveTextContent(/Also used by Outside Bowties · Direct lamp 1 and Mill Signals/);
    expect(pin).toBeEnabled();
    expect(screen.getByText('Selected · in conflict')).toBeInTheDocument();
  });

  it('leaves an uncontested selected pin in the selected state', () => {
    show({ outputHosts: contested, wiringFor: chosen(NODE_A, 2, 1) });
    const pin = within(screen.getByRole('group', { name: 'Pins on Yard Signals' })).getByRole('button', { name: /#2 H1-G/ });
    expect(pin).toHaveClass('selected');
  });
});

describe('WiringStep with three lamps', () => {
  const three = {
    lampSet: LAMP_SETS.searchlightThreeLed,
    lamps: LAMP_SETS.searchlightThreeLed.lamps,
    settings: { ...fakeView().settings, signalType: 'searchlightThreeLed' as const },
  };

  it('shows a row per lamp under the type\'s name', async () => {
    const actions = show({ ...three, wiringFor: chosen(NODE_A, 1, 2) });
    const lamps = screen.getByRole('region', { name: 'Lamps' });
    expect(within(lamps).getByRole('heading', { name: 'Head 1 · Searchlight, three LEDs' })).toBeInTheDocument();
    expect(within(lamps).getAllByRole('button').map((b) => b.getAttribute('aria-label')))
      .toEqual(['Red lamp: #1 H1-R', 'Yellow lamp: No pin', 'Green lamp: #2 H1-G']);
    expect(actions.placeLamp).not.toHaveBeenCalled();
  });

  it('emits the yellow lamp\'s pin', async () => {
    const actions = show({ ...three, wiringFor: chosen(NODE_A, 1, null) });
    await fireEvent.click(within(screen.getByRole('group', { name: 'Pins on Yard Signals' })).getByRole('button', { name: /#2 H1-G.*Free/ }));
    expect(actions.placeLamp).toHaveBeenCalledWith('sig-1', 'approach', 2);
  });
});

describe('WiringStep places a head by header', () => {
  const NAME = 'Put every lamp of head 1 on H1';
  const HINT = 'A pin places one lamp. A header places the whole head.';
  type Claimants = NonNullable<SignalOutputHost['outputs'][number]['claimants']>;
  const otherFacility: Claimants[number] = { kind: 'mast', mast: 2, facility: { facilityId: 'fac-1', name: 'Mill Signals' }, partId: 'sig-9' };
  const ownFacility: Claimants[number] = { kind: 'mast', mast: 1, facility: { facilityId: 'facility-under-edit', name: 'Cedar Hill' }, partId: 'sig-1' };
  const outside: Claimants[number] = { kind: 'mast', mast: 3 };
  /** One header with an L pin the two-LED head does not use. */
  const hostsWith = (claims: Partial<Record<number, Claimants>>): SignalOutputHost[] => [{
    ...HOSTS[0],
    outputs: ['R', 'G', 'L'].map((color, i) => ({
      ordinal: i + 1, label: `#${i + 1} H1-${color}`, owner: claims[i + 1] ? 'Mast 3' : null, claimants: claims[i + 1],
    })),
  }];

  it('puts every lamp on the header with one intent, then reselects the first unwired lamp and closes any owner card', async () => {
    const actions = show({ wiringFor: chosen(NODE_A, null, null) });
    const grid = screen.getByRole('group', { name: 'Pins on Yard Signals' });
    expect(screen.getByText(HINT)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Put every lamp of head 1 on H2' })).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: /Green lamp/ }));
    await fireEvent.click(within(grid).getByRole('button', { name: /#4 H2-L/ }));
    const header = within(grid).getByRole('button', { name: NAME });
    expect(header).toHaveAttribute('aria-pressed', 'false');

    await fireEvent.click(header);

    expect(actions.placeHeader).toHaveBeenCalledExactlyOnceWith('sig-1', { stop: 1, clear: 2 });
    expect(actions.placeLamp).not.toHaveBeenCalled();
    expect(screen.getByRole('button', { name: /Red lamp/ })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.queryByRole('region', { name: /not managed by Bowties/ })).not.toBeInTheDocument();
  });

  it('shows the header the head is already on as pressed and does nothing when it is picked again', async () => {
    const actions = show({ wiringFor: chosen(NODE_A, 1, 2) });
    const header = screen.getByRole('button', { name: NAME });
    expect(header).toHaveAttribute('aria-pressed', 'true');
    await fireEvent.click(header);
    expect(actions.placeHeader).not.toHaveBeenCalled();
  });

  it.each([
    { holder: 'another signal of this facility', claims: {}, sibling: [1, 2], reason: "Head 1 can't go on H1: B1 East uses G and R" },
    { holder: 'another facility', claims: { 2: [otherFacility] }, sibling: [], reason: "Head 1 can't go on H1: Mill Signals uses G" },
    { holder: 'something outside Bowties', claims: { 1: [outside] }, sibling: [], reason: "Head 1 can't go on H1: Outside Bowties · Mast 3 uses R" },
  ])('blocks a header with a pin held by $holder and says why', async ({ claims, sibling, reason }) => {
    const actions = show({
      outputHosts: hostsWith(claims),
      wiringFor: chosen(NODE_A, null, null),
      pinHolder: (_signalId: string, _nodeKey: string, output: number) =>
        (sibling as number[]).includes(output) ? { name: 'B1 East', lamp: 'stop' } : null,
    });
    const header = screen.getByRole('button', { name: NAME });
    expect(header).toHaveAttribute('aria-disabled', 'true');
    expect(header).toHaveAccessibleDescription(reason);
    expect(screen.getByText(reason)).toBeVisible();
    await fireEvent.click(header);
    expect(actions.placeHeader).not.toHaveBeenCalled();
  });

  it('names another facility\'s signal once, however many of its lamps hold the header', () => {
    const partName = vi.spyOn(effectiveLayoutStore, 'claimantPartName').mockReturnValue('B1 East');
    const claims = { 1: [{ ...otherFacility, lamp: 'stop' as const }], 2: [{ ...otherFacility, lamp: 'clear' as const }] };
    show({ outputHosts: hostsWith(claims), wiringFor: chosen(NODE_A, null, null) });
    expect(screen.getByRole('button', { name: NAME }))
      .toHaveAccessibleDescription("Head 1 can't go on H1: B1 East (Mill Signals) uses G and R");
    partName.mockRestore();
  });

  it.each([
    { pins: 'this signal chose, even when contested', claims: { 1: [outside], 2: [otherFacility] }, red: 1, green: 2 },
    { pins: 'this facility last saved and the edit has freed', claims: { 1: [ownFacility] }, red: null, green: null },
    { pins: 'the head does not use', claims: { 3: [otherFacility] }, red: null, green: null },
  ])('is not blocked by pins $pins', ({ claims, red, green }) => {
    show({ outputHosts: hostsWith(claims), wiringFor: chosen(NODE_A, red, green) });
    expect(screen.getByRole('button', { name: NAME })).not.toHaveAttribute('aria-disabled');
  });

  it('is not blocked by the board pins of a mixed lamp of this signal', () => {
    show({
      outputHosts: hostsWith({ 1: [outside] }),
      wiringFor: chosen(NODE_A, null, null),
      wiringAttentionFor: () => [{
        kind: 'mixed',
        issue: { kind: 'signalLampMixed', signalId: 'sig-1', lamp: 'stop', pins: [{ pin: 1, aspects: ['stop'] }] },
      }],
    });
    expect(screen.getByRole('button', { name: NAME })).not.toHaveAttribute('aria-disabled');
  });

  it('shows no hint when no header has every pin the lamps need', () => {
    show({ outputHosts: [{ ...HOSTS[0], outputs: HOSTS[0].outputs.slice(2) }], wiringFor: chosen(NODE_A, null, null) });
    expect(screen.queryByText(HINT)).not.toBeInTheDocument();
  });
});
