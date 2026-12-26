import { beforeEach, describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import type { Facility } from '$lib/api/facilities';
import type { MismatchDto } from '$lib/api/reread';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import FacilityPartMessages from './FacilityPartMessages.svelte';

const NODE = '020157000001';
const PANEL = {
  facilityId: 'p-1', templateId: 'panel', name: 'Test Panel', slotBindings: {},
  panel: { litWhen: 'occupied', entries: [{ entryId: 'e1', blockId: 'blk-1' }] },
} as unknown as Facility;
const DRIFT: MismatchDto = {
  nodeKey: NODE, path: 'seg:0/elem:0', space: 253, offset: '0x00000010', elementPath: null,
  kind: 'valueBreaksRule', effectiveValue: '8', rule: { kind: 'fixed', value: '10' },
  owner: { kind: 'facility', facilityId: 'p-1', name: 'Test Panel', partId: 'e1' },
  restoreValue: '10', resolutions: ['restore', 'changeSetup', 'leave'], explanations: [],
};
const CLASH = {
  facilityId: 'p-1', entryId: 'e1', nodeKey: NODE, pin: 8,
  claimant: { kind: 'mast' as const, mast: 1, lamp: 'stop' as const, facility: { facilityId: 'f-1', name: 'Test' } },
};
const CLASH_TEXT = /^Pin .* is also used by Test$/;

describe('FacilityPartMessages', () => {
  beforeEach(() => {
    facilitiesStore.reset();
    mismatchesStore.reset();
    facilitiesStore.hydrateBaseline([PANEL]);
    mismatchesStore.replace({ mismatches: [DRIFT], unchecked: [], pinClashes: [CLASH] }, 1);
  });

  it('draws blocking messages as alerts, before warning messages and the facility warnings', () => {
    render(FacilityPartMessages, {
      facilityId: 'p-1', edits: [], partId: 'e1',
      messages: [
        { severity: 'warning', text: 'A softer note.' },
        { severity: 'blocking', text: 'Choose a pin.' },
      ],
    });
    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('Choose a pin.');
    expect(screen.getAllByRole('alert')).toHaveLength(1);
    const soft = screen.getByText('A softer note.');
    const facility = screen.getByText(/the saved setting is 10/);
    expect(alert.compareDocumentPosition(soft) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(soft.compareDocumentPosition(facility) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('shows the facility pin-clash warning when no blocking message states the clash', () => {
    render(FacilityPartMessages, { facilityId: 'p-1', edits: [], partId: 'e1', messages: [] });
    expect(screen.getByText(CLASH_TEXT)).toBeInTheDocument();
  });

  it('hides the pin-clash warning for the pin a blocking message states, so the clash is said once', () => {
    render(FacilityPartMessages, {
      facilityId: 'p-1', edits: [], partId: 'e1',
      messages: [{ severity: 'blocking', text: '#8 is used by Test.', clashPin: { nodeKey: NODE, output: 8 } }],
    });
    expect(screen.getByRole('alert')).toHaveTextContent('#8 is used by Test.');
    expect(screen.queryByText(CLASH_TEXT)).toBeNull();
    expect(screen.getByText(/the saved setting is 10/)).toBeInTheDocument();
  });

  it('keeps the clash warning for a different pin than the blocking message states', () => {
    render(FacilityPartMessages, {
      facilityId: 'p-1', edits: [], partId: 'e1',
      messages: [{ severity: 'blocking', text: '#9 is used.', clashPin: { nodeKey: NODE, output: 9 } }],
    });
    expect(screen.getByText(CLASH_TEXT)).toBeInTheDocument();
  });
});
