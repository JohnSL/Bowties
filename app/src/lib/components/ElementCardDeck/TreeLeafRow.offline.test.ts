/**
 * Offline-mode component tests for TreeLeafRow.svelte — post edit-layer refactor.
 *
 * TreeLeafRow now reads display state from configChangesStore.changeLayers()
 * and routes edits through configEditor.applyEdit(). These tests verify:
 * - Draft layer annotation shows "Unsaved edit: {from} -> {to}"
 * - Persisted offline pending annotation shows "Bus: {baseline} | Pending: {pending}"
 * - Clicking "Revert" on a draft calls configChangesStore.revert()
 * - Clicking "Revert" on a persisted row calls pendingChangesStore.revertToBaseline()
 * - Annotations are suppressed while layoutOpenInProgress is true.
 */

import '@testing-library/jest-dom/vitest';
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import TreeLeafRow from './TreeLeafRow.svelte';
import { syncReviewRequestStore } from '$lib/stores/syncReviewRequest.svelte';
import type { LeafConfigNode } from '$lib/types/nodeTree';
import type { ChangeLayer } from '$lib/stores/configChanges.svelte';

// ─── Helpers ──────────────────────────────────────────────────────────────────

const NODE_ID = '05.02.01.00.00.00';

function readable<T>(value: T) {
  return {
    subscribe: (fn: (v: T) => void) => {
      fn(value);
      return () => {};
    },
  };
}

// ─── Mock configChangesStore (display layer) ──────────────────────────────────

let mockChangeLayers: ChangeLayer[] = [];
let mockVisibleValue: import('$lib/types/nodeTree').TreeConfigValue | null = null;

const mockRevert = vi.fn();

vi.mock('$lib/stores/configChanges.svelte', () => ({
  configChangesStore: {
    changeLayers: () => mockChangeLayers,
    visibleValue: () => mockVisibleValue,
    revert: (...args: unknown[]) => mockRevert(...args),
    hasDraftsForNode: vi.fn().mockReturnValue(false),
    draftEntries: vi.fn().mockReturnValue([]),
  },
}));

vi.mock('$lib/stores/configEditor.svelte', () => ({
  configEditor: { applyEdit: vi.fn() },
}));

// ─── Mock pendingChangesStore (persisted row revert) ─────────────────────────

const mockRevertToBaseline = vi.fn().mockResolvedValue(true);
const mockFindPersistedConfigChange = vi.fn().mockReturnValue(null);
let mockIsBusy = false;

vi.mock('$lib/stores/pendingChanges.svelte', () => ({
  pendingChangesStore: {
    get isBusy() { return mockIsBusy; },
    findPersistedConfigChange: (...args: unknown[]) => mockFindPersistedConfigChange(...args),
    revertToBaseline: (...args: unknown[]) => mockRevertToBaseline(...args),
  },
}));

let mockLayoutOpenInProgress = false;

vi.mock('$lib/stores/layoutOpenLifecycle', () => ({
  get layoutOpenInProgress() { return readable(mockLayoutOpenInProgress); },
  layoutOpenPhase: readable('idle'),
  setLayoutOpenPhase: vi.fn(),
  layoutOpenStatusText: readable(''),
}));

vi.mock('$lib/stores/layout.svelte', () => ({
  layoutStore: {
    isOfflineMode: true,
    hasLayoutFile: true,
    isDirty: false,
    markDirty: vi.fn(),
    setConnected: vi.fn(),
    activeContext: null,
  },
}));

vi.mock('$app/navigation', () => ({ goto: vi.fn() }));
vi.mock('$lib/stores/bowties.svelte', () => ({
  bowtieCatalogStore: {
    nodeSlotMap: new Map(),
    effectiveNodeSlotMap: new Map(),
    getDisplayName: vi.fn((id: string) => id),
    getRoleForSlot: vi.fn().mockReturnValue(null),
  },
}));
vi.mock('$lib/stores/nodeTree.svelte', () => ({
  nodeTreeStore: {
    trees: new Map(),
    getTree: vi.fn().mockReturnValue(null),
  },
}));
vi.mock('$lib/types/nodeTree', async () => {
  const actual = await vi.importActual('$lib/types/nodeTree');
  return {
    ...actual,
    buildElementLabel: vi.fn((_tree: any, leaf: any) => leaf.name ?? 'Unknown'),
  };
});
vi.mock('$lib/stores/bowtieFocus.svelte', () => ({
  bowtieFocusStore: { highlightedEventIdHex: null, focusBowtie: vi.fn(), clearFocus: vi.fn() },
}));
vi.mock('$lib/stores/configFocus.svelte', () => ({
  configFocusStore: {
    navigationRequest: null, leafFocusRequest: null,
    focusConfigField: vi.fn(), clearNavigation: vi.fn(), clearLeafFocus: vi.fn(), clearFocus: vi.fn(),
  },
}));
vi.mock('$lib/stores/connectionRequest.svelte', () => ({
  connectionRequestStore: { isRequested: false, complete: vi.fn(), request: vi.fn() },
}));
vi.mock('$lib/api/config', () => ({
  triggerAction: vi.fn().mockResolvedValue(undefined),
}));

// ─── Test setup ───────────────────────────────────────────────────────────────

beforeEach(() => {
  vi.clearAllMocks();
  mockChangeLayers = [];
  mockVisibleValue = null;
  mockRevertToBaseline.mockResolvedValue(true);
  mockFindPersistedConfigChange.mockReturnValue(null);
  mockIsBusy = false;
  mockLayoutOpenInProgress = false;
});

function makeLeaf(overrides: Partial<LeafConfigNode> = {}): LeafConfigNode {
  return {
    kind: 'leaf',
    name: 'Speed',
    description: null,
    elementType: 'int',
    address: 100,
    size: 1,
    space: 253,
    path: ['seg:0', 'elem:0'],
    value: { type: 'int', value: 3 },
    eventRole: null,
    constraints: null,
    ...overrides,
  };
}

// ─── Draft layer annotation tests ─────────────────────────────────────────────

describe('draft layer (unsaved edit)', () => {
  it('shows "Unsaved edit: X -> Y" when a draft layer exists over baseline', () => {
    mockChangeLayers = [
      { type: 'draft', value: { type: 'int', value: 7 } },
      { type: 'baseline', value: { type: 'int', value: 3 } },
    ];
    mockVisibleValue = { type: 'int', value: 7 };
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    expect(screen.getByText(/Unsaved edit: 3 → 7/)).toBeInTheDocument();
  });

  it('shows persisted planned value as "from" when draft is on top of offline pending', () => {
    mockChangeLayers = [
      { type: 'draft', value: { type: 'int', value: 3 } },
      { type: 'offlinePending', value: { type: 'int', value: 5 } },
      { type: 'baseline', value: { type: 'int', value: 0 } },
    ];
    mockVisibleValue = { type: 'int', value: 3 };
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    expect(screen.getByText(/Unsaved edit: 5 → 3/)).toBeInTheDocument();
  });

  it('shows a "Revert" button for the draft layer', () => {
    mockChangeLayers = [
      { type: 'draft', value: { type: 'int', value: 7 } },
      { type: 'baseline', value: { type: 'int', value: 3 } },
    ];
    mockVisibleValue = { type: 'int', value: 7 };
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    expect(screen.getByRole('button', { name: /revert to baseline/i })).toBeInTheDocument();
  });

  it('calls configChangesStore.revert on click', async () => {
    mockChangeLayers = [
      { type: 'draft', value: { type: 'int', value: 7 } },
      { type: 'baseline', value: { type: 'int', value: 3 } },
    ];
    mockVisibleValue = { type: 'int', value: 7 };
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    await fireEvent.click(screen.getByRole('button', { name: /revert to baseline/i }));
    expect(mockRevert).toHaveBeenCalled();
  });

  it('does not show draft annotation when no draft layer exists', () => {
    mockChangeLayers = [{ type: 'baseline', value: { type: 'int', value: 3 } }];
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    expect(screen.queryByText(/Unsaved edit/)).not.toBeInTheDocument();
  });
});

// ─── Persisted offline pending tests ──────────────────────────────────────────

describe('persisted offline pending', () => {
  it('shows "Bus: X | Pending: Y" when offline pending layer exists', () => {
    mockChangeLayers = [
      { type: 'offlinePending', value: { type: 'int', value: 7 } },
      { type: 'baseline', value: { type: 'int', value: 3 } },
    ];
    mockVisibleValue = { type: 'int', value: 7 };
    mockFindPersistedConfigChange.mockReturnValue({
      changeId: 'persisted-1', kind: 'config', nodeId: NODE_ID,
      space: 253, offset: '0x00000064', baselineValue: '3', plannedValue: '7', status: 'pending',
    });
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    expect(screen.getByText(/Bus: 3 \| Pending: 7/)).toBeInTheDocument();
  });

  it.each(['conflict', 'failed'] as const)(
    'shows the reason on the field when its waiting row is %s',
    (status) => {
      mockChangeLayers = [
        { type: 'offlinePending', value: { type: 'int', value: 7 } },
        { type: 'baseline', value: { type: 'int', value: 3 } },
      ];
      mockVisibleValue = { type: 'int', value: 7 };
      mockFindPersistedConfigChange.mockReturnValue({
        changeId: 'persisted-1', kind: 'config', nodeId: NODE_ID,
        space: 253, offset: '0x00000064', baselineValue: '3', plannedValue: '7',
        status, error: 'The board kept 3',
      });
      render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
      expect(screen.getByRole('alert')).toHaveTextContent('The board kept 3');
    },
  );

  describe('Review in Sync Panel on the Not written marker', () => {
    function renderNotWritten() {
      mockChangeLayers = [
        { type: 'offlinePending', value: { type: 'int', value: 7 } },
        { type: 'baseline', value: { type: 'int', value: 3 } },
      ];
      mockVisibleValue = { type: 'int', value: 7 };
      mockFindPersistedConfigChange.mockReturnValue({
        changeId: 'persisted-1', kind: 'config', nodeId: NODE_ID,
        space: 253, offset: '0x00000064', baselineValue: '3', plannedValue: '7',
        status: 'failed', error: 'The board kept 3',
      });
      render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    }

    afterEach(async () => {
      const { layoutStore } = await import('$lib/stores/layout.svelte');
      (layoutStore as any).isConnected = false;
      syncReviewRequestStore.clear();
    });

    it('is offered while connected and asks the page to open the Sync Panel', async () => {
      const { layoutStore } = await import('$lib/stores/layout.svelte');
      (layoutStore as any).isConnected = true;
      renderNotWritten();
      await fireEvent.click(screen.getByRole('button', { name: 'Review in Sync Panel' }));
      expect(syncReviewRequestStore.pending).toBe(true);
    });

    it('is hidden while offline', () => {
      renderNotWritten();
      expect(screen.getByRole('alert')).toHaveTextContent('The board kept 3');
      expect(screen.queryByRole('button', { name: 'Review in Sync Panel' })).not.toBeInTheDocument();
    });
  });

  it('shows no not-written reason for a plain pending row', () => {
    mockChangeLayers = [
      { type: 'offlinePending', value: { type: 'int', value: 7 } },
      { type: 'baseline', value: { type: 'int', value: 3 } },
    ];
    mockVisibleValue = { type: 'int', value: 7 };
    mockFindPersistedConfigChange.mockReturnValue({
      changeId: 'persisted-1', kind: 'config', nodeId: NODE_ID,
      space: 253, offset: '0x00000064', baselineValue: '3', plannedValue: '7', status: 'pending',
    });
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('renders offline-pending row with the pending style', () => {
    mockChangeLayers = [
      { type: 'offlinePending', value: { type: 'int', value: 7 } },
      { type: 'baseline', value: { type: 'int', value: 3 } },
    ];
    mockVisibleValue = { type: 'int', value: 7 };
    mockFindPersistedConfigChange.mockReturnValue({
      changeId: 'persisted-1', kind: 'config', nodeId: NODE_ID,
      space: 253, offset: '0x00000064', baselineValue: '3', plannedValue: '7', status: 'pending',
    });
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    const row = screen.getByRole('listitem');
    expect(row).toHaveClass('offline-pending');
    expect(row).not.toHaveClass('dirty');
  });

  it('calls pendingChangesStore.revertToBaseline on persisted revert click', async () => {
    mockChangeLayers = [
      { type: 'offlinePending', value: { type: 'int', value: 7 } },
      { type: 'baseline', value: { type: 'int', value: 3 } },
    ];
    mockVisibleValue = { type: 'int', value: 7 };
    mockFindPersistedConfigChange.mockReturnValue({
      changeId: 'persisted-99', kind: 'config', nodeId: NODE_ID,
      space: 253, offset: '0x00000064', baselineValue: '3', plannedValue: '7', status: 'pending',
    });
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    await fireEvent.click(screen.getByRole('button', { name: /revert to baseline/i }));
    expect(mockRevertToBaseline).toHaveBeenCalledWith('persisted-99');
  });

  it('does not mark layout dirty after persisted revert (tracked via revertedPersistedCount instead)', async () => {
    const { layoutStore } = await import('$lib/stores/layout.svelte');
    mockChangeLayers = [
      { type: 'offlinePending', value: { type: 'int', value: 7 } },
      { type: 'baseline', value: { type: 'int', value: 3 } },
    ];
    mockVisibleValue = { type: 'int', value: 7 };
    mockFindPersistedConfigChange.mockReturnValue({
      changeId: 'persisted-1', kind: 'config', nodeId: NODE_ID,
      space: 253, offset: '0x00000064', baselineValue: '3', plannedValue: '7', status: 'pending',
    });
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    await fireEvent.click(screen.getByRole('button', { name: /revert to baseline/i }));
    expect(layoutStore.markDirty).not.toHaveBeenCalled();
  });
});

// ─── Lifecycle suppression ────────────────────────────────────────────────────

describe('indicators suppressed during layout open', () => {
  it('does not show draft annotation while layout is opening', () => {
    mockLayoutOpenInProgress = true;
    mockChangeLayers = [
      { type: 'draft', value: { type: 'int', value: 7 } },
      { type: 'baseline', value: { type: 'int', value: 3 } },
    ];
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    expect(screen.queryByText(/Unsaved edit/)).not.toBeInTheDocument();
  });

  it('does not show persisted annotation while layout is opening', () => {
    mockLayoutOpenInProgress = true;
    mockChangeLayers = [
      { type: 'offlinePending', value: { type: 'int', value: 7 } },
      { type: 'baseline', value: { type: 'int', value: 3 } },
    ];
    render(TreeLeafRow, { props: { leaf: makeLeaf(), nodeId: NODE_ID } });
    expect(screen.queryByText(/Bus:.*Pending:/)).not.toBeInTheDocument();
  });
});

// ─── A Pending Change left on a value kept out of the layout ──────────────────

describe('waiting row on a value kept out of the layout', () => {
  const row = {
    changeId: 'persisted-7', kind: 'config', nodeId: NODE_ID,
    space: 253, offset: '0x00000064', baselineValue: '3', plannedValue: '5', status: 'pending',
  };

  function renderExcluded(reading: number | null) {
    mockChangeLayers = [
      { type: 'offlinePending', value: { type: 'int', value: 5 } },
      ...(reading === null ? [] : [{ type: 'baseline' as const, value: { type: 'int' as const, value: reading } }]),
    ];
    mockVisibleValue = { type: 'int', value: 5 };
    mockFindPersistedConfigChange.mockReturnValue(row);
    const leaf = makeLeaf({
      readOnly: true,
      excludedFromLayout: true,
      value: reading === null ? null : { type: 'int', value: reading },
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
  }

  it('shows the reading, not the planned value', () => {
    renderExcluded(14);
    expect(screen.getByRole('spinbutton')).toHaveValue(14);
    expect(screen.getByText(/Bus: 14 \| Pending: 5/)).toBeInTheDocument();
  });

  it('shows no value without a reading, and the row can still be discarded', async () => {
    renderExcluded(null);
    expect(screen.queryByRole('spinbutton')).not.toBeInTheDocument();
    expect(screen.getByText('Pending: 5')).toBeInTheDocument();
    expect(screen.queryByText(/Bus:/)).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: /revert to baseline/i }));
    expect(mockRevertToBaseline).toHaveBeenCalledWith('persisted-7');
  });
});
