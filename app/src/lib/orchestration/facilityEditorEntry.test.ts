import { describe, it, expect, vi, beforeEach } from 'vitest';

const { facilities, startAbs, startPanel } = vi.hoisted(() => ({
  facilities: [] as any[],
  startAbs: vi.fn(async (_id: string) => {}),
  startPanel: vi.fn(async (_id: string) => {}),
}));

vi.mock('$lib/layout', () => ({ facilitiesView: { get facilities() { return facilities; } } }));
vi.mock('$lib/orchestration/blockSignalsEditorOrchestrator', () => ({ startEditBlockSignalsEditor: startAbs }));
vi.mock('$lib/orchestration/panelEditorOrchestrator', () => ({ panelEditorActions: { startPanelEdit: startPanel } }));

import { openFacilityEditor } from './facilityEditorEntry';

describe('openFacilityEditor (Spec 022 / S8)', () => {
  beforeEach(() => {
    facilities.length = 0;
    startAbs.mockClear();
    startPanel.mockClear();
  });

  it('opens the Automatic Block Signals editor for a block-signals facility', async () => {
    facilities.push({ facilityId: 'abs-1', blockSignals: { signals: [] } });
    await openFacilityEditor('abs-1');
    expect(startAbs).toHaveBeenCalledWith('abs-1');
    expect(startPanel).not.toHaveBeenCalled();
  });

  it('opens the Panel editor for a panel facility', async () => {
    facilities.push({ facilityId: 'panel-1', panel: { litWhen: 'occupied', entries: [] } });
    await openFacilityEditor('panel-1');
    expect(startPanel).toHaveBeenCalledWith('panel-1');
    expect(startAbs).not.toHaveBeenCalled();
  });

  it('does nothing for an unknown facility or one with no editor', async () => {
    facilities.push({ facilityId: 'other-1' });
    await openFacilityEditor('other-1');
    await openFacilityEditor('missing');
    expect(startAbs).not.toHaveBeenCalled();
    expect(startPanel).not.toHaveBeenCalled();
  });
});
