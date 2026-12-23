import { beforeEach, describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import type { Facility } from '$lib/api/facilities';
import type { MismatchDto } from '$lib/api/reread';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import FacilityEditorWarnings from './FacilityEditorWarnings.svelte';

const NODE = '020157000001';
const ABS = {
  facilityId: 'f-1', templateId: 'automatic-block-signals', name: 'Main ABS', slotBindings: {},
  blockSignals: { signals: [{ signalId: 'sig-a', name: 'B3 East' }] },
} as unknown as Facility;
const DRIFT: MismatchDto = {
  nodeKey: NODE, path: 'seg:0/elem:0', space: 253, offset: '0x00000010', elementPath: null,
  kind: 'valueBreaksRule', effectiveValue: '8', rule: { kind: 'fixed', value: '10' },
  owner: { kind: 'facility', facilityId: 'f-1', name: 'Main ABS', partId: 'sig-a' },
  restoreValue: '10', resolutions: ['restore', 'changeSetup', 'leave'], explanations: [],
};

const LIST = { name: 'Done changes these board values back' };
const PUTS_BACK = [{ nodeKey: NODE, space: 253, address: 16, path: 'p', value: { type: 'int', value: 10 } as const }];

describe('FacilityEditorWarnings', () => {
  beforeEach(() => {
    facilitiesStore.reset();
    mismatchesStore.reset();
    facilitiesStore.hydrateBaseline([ABS]);
    mismatchesStore.replace({ mismatches: [DRIFT], unchecked: [], pinClashes: [] }, 1);
  });

  it("says what Done does with a part's warning, from the check's edits", () => {
    render(FacilityEditorWarnings, { facilityId: 'f-1', edits: PUTS_BACK, show: 'part', partId: 'sig-a' });
    expect(screen.getByText(/the saved setting is 10\. Done puts back 10\.$/)).toBeInTheDocument();
    expect(screen.queryByRole('list', LIST)).toBeNull();
  });

  it('shows the warning without a Done outcome before any check has run', () => {
    render(FacilityEditorWarnings, { facilityId: 'f-1', edits: [], show: 'part', partId: 'sig-a' });
    expect(screen.getByText(/the saved setting is 10\.$/)).toBeInTheDocument();
  });

  it("keeps a part's warning out of the top block, which holds only warnings about no part", () => {
    mismatchesStore.replace({
      mismatches: [DRIFT], pinClashes: [],
      unchecked: [{ facilityId: 'f-1', name: 'Main ABS', nodeKeys: [NODE], reason: 'signalWiringMissing', detail: 'no wiring saved' }],
    }, 2);
    render(FacilityEditorWarnings, { facilityId: 'f-1', edits: PUTS_BACK, partIds: ['sig-a'] });
    expect(screen.getByText(/Bowties couldn't check this facility/)).toBeInTheDocument();
    expect(screen.queryByText(/the saved setting is 10/)).toBeNull();
    expect(screen.queryByRole('list', LIST)).toBeNull();
  });

  it('drops the top-block "can\'t check" when the cause is a mixed lamp, which the lamp pane already explains', () => {
    mismatchesStore.replace({
      mismatches: [], pinClashes: [],
      unchecked: [{ facilityId: 'f-1', name: 'Main ABS', nodeKeys: [NODE], reason: 'signalLampMixed', detail: 'mixed' }],
    }, 2);
    render(FacilityEditorWarnings, { facilityId: 'f-1', edits: [], partIds: ['sig-a'] });
    expect(screen.queryByText(/couldn't check this facility/)).toBeNull();
    expect(screen.queryByText(/can't compare/)).toBeNull();
  });

  it('keeps a warning about a part the editor does not show in the top block', () => {
    render(FacilityEditorWarnings, { facilityId: 'f-1', edits: [], partIds: ['sig-other'] });
    expect(screen.getByText(/the saved setting is 10\.$/)).toBeInTheDocument();
  });

  it('lists the board values Done changes back, and only that, for the Done button', () => {
    render(FacilityEditorWarnings, { facilityId: 'f-1', edits: PUTS_BACK, show: 'doneChanges' });
    expect(screen.getByRole('list', LIST)).toBeInTheDocument();
    expect(screen.queryByText(/the saved setting is 10/)).toBeNull();
  });

  it('shows no Done list when Done changes nothing back', () => {
    render(FacilityEditorWarnings, { facilityId: 'f-1', edits: [], show: 'doneChanges' });
    expect(screen.queryByRole('list', LIST)).toBeNull();
  });
});
