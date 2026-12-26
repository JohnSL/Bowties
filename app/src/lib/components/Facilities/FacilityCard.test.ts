/**
 * Spec 018 / S6 (D5) — `FacilityCard.svelte` renders the status pill via the
 * `effectiveLayoutStore.facilityStatus` facade (single-owner derivation per
 * ADR-0004).
 */

import { describe, it, expect, beforeEach, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import type { BehaviorTemplate } from '$lib/api/behaviorTemplates';
import type { InformationChannel } from '$lib/api/channels';
import type { Facility } from '$lib/api/facilities';
import type { FacilityDiagramEntry } from '$lib/stores/facilityDiagrams.svelte';

const listBehaviorTemplatesMock = vi.fn<() => Promise<BehaviorTemplate[]>>(async () => []);
vi.mock('$lib/api/behaviorTemplates', () => ({
  listBehaviorTemplates: listBehaviorTemplatesMock,
}));
vi.mock('$lib/api/facilities', () => ({
  listFacilities: async () => [] as Facility[],
}));
vi.mock('$lib/api/channels', () => ({
  listChannels: async () => [],
}));

const { effectiveLayoutStore } = await import('$lib/layout/effectiveLayoutStore.svelte');
const { facilitiesStore } = await import('$lib/stores/facilities.svelte');
const { behaviorTemplatesStore } = await import('$lib/stores/behaviorTemplates.svelte');
const { channelsStore } = await import('$lib/stores/channels.svelte');
const FacilityCard = (await import('./FacilityCard.svelte')).default;

const SUPPORTED_TEMPLATE: BehaviorTemplate = {
  templateId: 'automatic-block-signals',
  displayName: 'Automatic Block Signals',
  slots: [{ label: 'signals', displayLabel: 'signals', kind: 'consumer', requiredRole: 'signal-indication', minChannels: 1, maxChannels: null }],
  mapping: [],
};

beforeEach(async () => {
  channelsStore.reset();
  facilitiesStore.reset();
  behaviorTemplatesStore.reset();
  listBehaviorTemplatesMock.mockResolvedValue([SUPPORTED_TEMPLATE]);
  await behaviorTemplatesStore.loadBehaviorTemplates();
});

function facility(id: string, slots: Record<string, string[]>): Facility {
  return { facilityId: id, templateId: 'automatic-block-signals', name: 'Mainline', slotBindings: { signals: slots.output ?? [] } };
}

describe('FacilityCard status pill (Spec 018 / S6 — D5)', () => {
  it('reads Incomplete from the facade when a required slot is empty', () => {
    const f = facility('f-1', { input: ['ch-bod-1'], output: [] });
    facilitiesStore.hydrateBaseline([f]);
    const spy = vi.spyOn(effectiveLayoutStore, 'facilityStatus');
    render(FacilityCard, { props: { facility: f, template: SUPPORTED_TEMPLATE } });
    expect(screen.getByText(/^Incomplete$/)).toBeInTheDocument();
    expect(spy).toHaveBeenCalledWith('f-1');
    spy.mockRestore();
  });

  it('reads Wired from the facade when every required slot is filled', () => {
    const f = facility('f-1', { input: ['ch-bod-1'], output: ['ch-lamp-2'] });
    facilitiesStore.hydrateBaseline([f]);
    const spy = vi.spyOn(effectiveLayoutStore, 'facilityStatus');
    render(FacilityCard, { props: { facility: f, template: SUPPORTED_TEMPLATE } });
    expect(screen.getByText(/^Wired$/)).toBeInTheDocument();
    expect(spy).toHaveBeenCalledWith('f-1');
    spy.mockRestore();
  });

  it('follows the facade even when a stubbed override returns different values', () => {
    const f = facility('f-1', { input: [], output: [] });
    facilitiesStore.hydrateBaseline([f]);
    // Force the facade to claim the facility is Wired even though its slots
    // are empty; the card must reflect what the facade says.
    vi.spyOn(effectiveLayoutStore, 'facilityStatus').mockReturnValue('Wired');
    render(FacilityCard, { props: { facility: f, template: SUPPORTED_TEMPLATE } });
    expect(screen.getByText(/^Wired$/)).toBeInTheDocument();
  });

});

describe('FacilityCard Automatic Block Signals (Spec 020 / E1a)', () => {
  const ABS: BehaviorTemplate = {
    templateId: 'automatic-block-signals',
    displayName: 'Automatic Block Signals',
    slots: [{ label: 'signals', displayLabel: 'signals', kind: 'consumer', requiredRole: 'signal-indication', minChannels: 1, maxChannels: null }],
    mapping: [],
  };
  const signal: InformationChannel = {
    id: 'sig-1',
    name: 'Mill curve East',
    role: 'signal-indication',
    style: 'two-driver-rg-signal',
    ownership: 'user-owned',
    binding: { kind: 'signalLccRgOutputs', nodeKey: '020157000001' },
  };
  const absFacility: Facility = { facilityId: 'f-abs', templateId: 'automatic-block-signals', name: 'ABS East', slotBindings: { signals: [signal.id] } };

  it('says the track is being drawn while the diagram is loading or absent', () => {
    facilitiesStore.hydrateBaseline([absFacility]);
    const { unmount } = render(FacilityCard, { props: { facility: absFacility, template: ABS } });
    expect(screen.getByText('Drawing the track…')).toBeInTheDocument();
    unmount();

    render(FacilityCard, { props: { facility: absFacility, template: ABS, diagram: { status: 'loading', key: 'k' } } });
    expect(screen.getByText('Drawing the track…')).toBeInTheDocument();
    expect(screen.queryByText(/Red .* Green/)).toBeNull();
  });

  it('says the diagram could not be drawn and shows the error when the preview failed', () => {
    facilitiesStore.hydrateBaseline([absFacility]);
    render(FacilityCard, { props: { facility: absFacility, template: ABS, diagram: { status: 'failed', key: 'k', error: 'Node offline' } } });
    expect(screen.getByText(/The track diagram couldn't be drawn\./)).toHaveTextContent('Node offline');
    expect(screen.queryByText('Drawing the track…')).toBeNull();
  });

  it("marks a signal with a warning on the card's track diagram, and none without one", async () => {
    const { mismatchesStore } = await import('$lib/stores/mismatches.svelte');
    const f: Facility = {
      ...absFacility,
      blockSignals: { signals: [{ signalId: 'sig-a', name: 'B3 East' }] } as unknown as Facility['blockSignals'],
    };
    facilitiesStore.hydrateBaseline([f]);
    const preview = {
      facilityName: 'ABS East',
      blocks: [{ blockId: 'a', name: 'Cedar Hill', joinedToPrevious: false, turnouts: [] }],
      direction: 'eastward', movements: 'oneDirection',
      entranceEnd: { kind: 'unknown' }, exitEnd: { kind: 'unknown' },
      signals: [{
        signalId: 'sig-a', name: 'B3 East', governs: 'eastward', run: 'withList', entranceBlockId: 'a',
        protectedBlockIds: ['a'], turnoutIds: [], settings: { aspects: 3, approachLighting: 'alwaysLit' },
        overridden: false, next: { kind: 'nothingBeyond' }, rules: [], observation: 'unavailable',
      }],
    };
    const diagram = { status: 'ready', key: 'k', preview } as unknown as FacilityDiagramEntry;

    const first = render(FacilityCard, { props: { facility: f, template: ABS, diagram } });
    expect(first.container.querySelector('.signal-warning')).toBeNull();
    first.unmount();

    mismatchesStore.replace({ mismatches: [], pinClashes: [], unchecked: [
      { facilityId: 'f-abs', name: 'ABS East', nodeKeys: [], reason: 'signalLampMixed', detail: 'x', partId: 'sig-a', lamp: 'stop' },
    ] }, 1);
    const second = render(FacilityCard, { props: { facility: f, template: ABS, diagram } });
    expect(second.container.querySelectorAll('.signal-warning')).toHaveLength(1);
    expect(screen.getByText('B3 East has a warning')).toBeInTheDocument();
    expect(screen.getByTestId('attention-summary')).toHaveTextContent('1 needs attention · Open Edit to review');
    expect(screen.queryByTestId('facility-warnings')).toBeNull();
    mismatchesStore.reset();
  });

  it('offers Edit on an Automatic Block Signals card and emits the edit intent', async () => {
    const f: Facility = { facilityId: 'f-abs', templateId: 'automatic-block-signals', name: 'ABS East', slotBindings: { signals: [] } };
    facilitiesStore.hydrateBaseline([f]);
    const onEdit = vi.fn();

    render(FacilityCard, { props: { facility: f, template: ABS, onEdit } });
    await fireEvent.click(screen.getByRole('button', { name: 'Edit facility' }));

    expect(onEdit).toHaveBeenCalledWith('f-abs');
  });

  it('offers no Add channel picker when the signals slot is empty', () => {
    const f: Facility = { facilityId: 'f-abs', templateId: 'automatic-block-signals', name: 'ABS East', slotBindings: { signals: [] } };
    facilitiesStore.hydrateBaseline([f]);

    render(FacilityCard, { props: { facility: f, template: ABS } });

    expect(screen.queryByTestId('add-channel-button')).toBeNull();
  });
});

describe('FacilityCard write outcome (Spec 020 / E5-T4)', () => {
  it('shows each board waiting with its reason and never the Wired pill', async () => {
    const { pendingChangesStore } = await import('$lib/stores/pendingChanges.svelte');
    const f = facility('f-1', { input: ['ch-bod-1'], output: ['ch-lamp-2'] });
    facilitiesStore.hydrateBaseline([f]);
    const row = (changeId: string, nodeId: string, status: 'failed' | 'pending', error?: string) => ({
      changeId, kind: 'config' as const, nodeId, space: 253, offset: `0x${changeId}`,
      baselineValue: '0', plannedValue: '1', status, ...(error ? { error } : {}),
      origin: { facilityId: 'f-1' },
    });
    pendingChangesStore.setRows([
      row('1', '05.02.01.02.03.00', 'failed', 'Timed out'),
      row('2', '05.02.01.02.03.00', 'pending'),
      row('3', '05.02.01.02.03.01', 'pending'),
    ]);

    render(FacilityCard, { props: { facility: f, template: SUPPORTED_TEMPLATE } });

    expect(screen.queryByText(/^Wired$/)).toBeNull();
    expect(screen.getByText(/^Waiting$/)).toBeInTheDocument();
    expect(screen.getByText(/1 change waiting on .*: Timed out/)).toBeInTheDocument();
    expect(screen.getAllByText(/1 change not yet written to /)).toHaveLength(2);
    pendingChangesStore.clear();
  });
});

describe('FacilityCard board check (Spec 022 / S8)', () => {
  const FACILITY_OWNER = { kind: 'facility' as const, facilityId: 'f-1', name: 'Mainline' };
  const mismatchOf = (path: string, explanation: string) => ({
    nodeKey: '020157000001', path, space: 253, offset: '0x00000010', elementPath: ['seg:0', 'elem:3'],
    kind: 'valueBreaksRule' as const, effectiveValue: '9', rule: { kind: 'fixed' as const, value: '5' }, owner: FACILITY_OWNER,
    restoreValue: '5', resolutions: ['restore' as const, 'changeSetup' as const, 'leave' as const], explanations: [explanation],
  });

  it('warns about each differing field, saying what is on the board and the saved setting, summarising them on the card', async () => {
    const { mismatchesStore } = await import('$lib/stores/mismatches.svelte');
    const f = facility('f-1', { input: ['ch-bod-1'], output: ['ch-lamp-2'] });
    facilitiesStore.hydrateBaseline([f]);
    mismatchesStore.replace({ unchecked: [], pinClashes: [], mismatches: [
      mismatchOf('seg:0/elem:3', 'Needs Lamp 1 on'), mismatchOf('seg:0/elem:4', 'Needs Lamp 2 on'),
    ] }, 1);

    render(FacilityCard, { props: { facility: f, template: SUPPORTED_TEMPLATE } });

    expect(screen.getByTestId('attention-summary')).toHaveTextContent('2 need attention · Open Edit to review');
    expect(screen.queryByText(/On the board/)).toBeNull();
    expect(screen.getByText('Wired · 2 to fix')).toBeInTheDocument();
    mismatchesStore.replace({ unchecked: [], pinClashes: [], mismatches: [] }, 4);
  });

  it('counts a drifted field on the card without its CDI path', async () => {
    const { mismatchesStore } = await import('$lib/stores/mismatches.svelte');
    const f = facility('f-1', { input: ['ch-bod-1'], output: ['ch-lamp-2'] });
    facilitiesStore.hydrateBaseline([f]);
    mismatchesStore.replace({ unchecked: [], pinClashes: [], mismatches: [
      { ...mismatchOf('Rule to Aspect.Mast.B3 East (1).Rule.Rule 1.Appearance.Lamp 1.Lamp Selection', ''), owner: { ...FACILITY_OWNER, role: { kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' } } },
    ] }, 10);

    render(FacilityCard, { props: { facility: f, template: SUPPORTED_TEMPLATE } });

    expect(screen.getByTestId('attention-summary')).toHaveTextContent('1 needs attention · Open Edit to review');
    expect(screen.queryByText(/Rule to Aspect/)).toBeNull();
    mismatchesStore.replace({ unchecked: [], pinClashes: [], mismatches: [] }, 11);
  });
});

describe('FacilityCard can\'t-check notice (Spec 022 / S8)', () => {
  it('counts a facility that could not be checked as needing attention', async () => {
    const { mismatchesStore } = await import('$lib/stores/mismatches.svelte');
    const f = facility('f-1', { input: ['ch-bod-1'], output: ['ch-lamp-2'] });
    facilitiesStore.hydrateBaseline([f]);
    mismatchesStore.replace({ mismatches: [], pinClashes: [], unchecked: [
      { facilityId: 'f-1', name: 'Mainline', nodeKeys: ['020157000001'], reason: 'signalWiringMissing', detail: 'no signal wiring saved' },
    ] }, 12);

    render(FacilityCard, { props: { facility: f, template: SUPPORTED_TEMPLATE } });

    expect(screen.getByTestId('attention-summary')).toHaveTextContent('1 needs attention · Open Edit to review');
    expect(screen.queryByText(/Can't check/)).toBeNull();
    expect(screen.getByText('Wired · 1 to fix')).toBeInTheDocument();
    mismatchesStore.replace({ unchecked: [], pinClashes: [], mismatches: [] }, 13);
  });

  it('counts a mixed lamp on the card without the raw detail', async () => {
    const { mismatchesStore } = await import('$lib/stores/mismatches.svelte');
    const f: Facility = {
      ...facility('f-1', { input: ['ch-bod-1'], output: ['ch-lamp-2'] }),
      blockSignals: { signals: [{ signalId: 'sig-a', name: 'B3 East' }] } as unknown as Facility['blockSignals'],
    };
    facilitiesStore.hydrateBaseline([f]);
    mismatchesStore.replace({ mismatches: [], pinClashes: [], unchecked: [
      { facilityId: 'f-1', name: 'Mainline', nodeKeys: ['020157000001'], reason: 'signalLampMixed', detail: 'raw detail', partId: 'sig-a', lamp: 'stop' },
    ] }, 14);

    render(FacilityCard, { props: { facility: f, template: SUPPORTED_TEMPLATE } });

    expect(screen.getByTestId('attention-summary')).toHaveTextContent('1 needs attention · Open Edit to review');
    expect(screen.queryByText(/raw detail/)).toBeNull();
    mismatchesStore.replace({ unchecked: [], pinClashes: [], mismatches: [] }, 15);
  });
});
