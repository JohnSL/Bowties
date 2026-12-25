/**
 * Spec 007: Tests for TreeLeafRow.svelte
 *
 * Covers:
 * - Displays leaf name and formatted value (horizontal layout)
 * - Inline descriptions visible by default, truncation toggle for long text
 * - Enum values mapped to labels via mapEntries
 * - Event IDs: monospace dotted hex, "(not set)" for all-zeros
 * - Event role badge displays correctly
 * - "Used in" bowtie cross-reference link
 *
 * Updated for plan-cdiConfigNavigator Steps 4-6.
 */

import '@testing-library/jest-dom/vitest';
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import TreeLeafRow from './TreeLeafRow.svelte';
import type { LeafConfigNode, TreeConfigValue } from '$lib/types/nodeTree';
import type { BowtieCard } from '$lib/api/tauri';
import { editKeyForLeaf } from '$lib/utils/editKey';
import { triggerAction } from '$lib/api/config';
import { capturedChangesStore } from '$lib/stores/capturedChanges.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import { nodeRereadStore } from '$lib/stores/nodeReread.svelte';

const { restoreMismatchMock } = vi.hoisted(() => ({ restoreMismatchMock: vi.fn() }));
vi.mock('$lib/orchestration/mismatchResolutionOrchestrator', () => ({ restoreMismatch: restoreMismatchMock }));

const mockApplyEdit = vi.fn();

let mockLayers: import('$lib/stores/configChanges.svelte').ChangeLayer[] = [];
let mockVisible: TreeConfigValue | null = null;

vi.mock('$lib/stores/configChanges.svelte', () => ({
  configChangesStore: {
    changeLayers: () => mockLayers,
    visibleValue: () => mockVisible,
    revert: vi.fn(),
    hasDraftsForNode: vi.fn().mockReturnValue(false),
    draftEntries: vi.fn().mockReturnValue([]),
  },
}));

vi.mock('$lib/stores/configEditor.svelte', () => ({
  configEditor: {
    applyEdit: (...args: unknown[]) => mockApplyEdit(...args),
  },
}));

// A field edit may only refresh compatibility warnings; staging a repair is the
// daughterboard selection change's job (spec 022 FR-019/FR-023). The mock exposes
// only the refresh entry point, so any other call from the component fails.
const mockRefreshCompatibility = vi.fn();
vi.mock('$lib/orchestration/connectorSelectionOrchestrator', () => ({
  refreshConnectorCompatibilityWarnings: (...args: unknown[]) => mockRefreshCompatibility(...args),
}));

// Mock $app/navigation
vi.mock('$app/navigation', () => ({
  goto: vi.fn(),
}));

// Mock bowties store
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
  bowtieFocusStore: {
    highlightedEventIdHex: null,
    focusBowtie: vi.fn(),
    clearFocus: vi.fn(),
  },
}));

vi.mock('$lib/stores/configFocus.svelte', () => ({
  configFocusStore: {
    navigationRequest: null,
    leafFocusRequest: null,
    focusConfigField: vi.fn(),
    clearNavigation: vi.fn(),
    clearLeafFocus: vi.fn(),
    clearFocus: vi.fn(),
  },
}));

vi.mock('$lib/api/config', () => ({
  triggerAction: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('$lib/stores/pendingChanges.svelte', () => ({
  pendingChangesStore: {
    isBusy: false,
    findPersistedConfigChange: vi.fn().mockReturnValue(null),
    revertToBaseline: vi.fn().mockResolvedValue(true),
  },
}));

vi.mock('$lib/stores/layout.svelte', () => ({
  layoutStore: {
    isOfflineMode: false,
    hasLayoutFile: false,
    isDirty: false,
    markDirty: vi.fn(),
  },
}));

vi.mock('$lib/stores/layoutOpenLifecycle', () => {
  const readable = (val: unknown) => ({ subscribe: (fn: (v: unknown) => void) => { fn(val); return () => {}; } });
  return {
    layoutOpenInProgress: readable(false),
    layoutOpenPhase: readable('idle'),
    setLayoutOpenPhase: vi.fn(),
    layoutOpenStatusText: readable(''),
  };
});

vi.mock('$lib/stores/connectionRequest.svelte', () => ({
  connectionRequestStore: { isRequested: false, complete: vi.fn(), request: vi.fn() },
}));

function makeLeaf(overrides: Partial<LeafConfigNode> = {}): LeafConfigNode {
  return {
    kind: 'leaf',
    name: 'Test Field',
    description: null,
    elementType: 'int',
    address: 0,
    size: 1,
    space: 253,
    path: ['seg:0', 'elem:0'],
    value: null,
    eventRole: null,
    constraints: null,
    ...overrides,
  };
}

function makeBowtie(overrides: Partial<BowtieCard> = {}): BowtieCard {
  return {
    event_id_hex: '05.02.01.02.03.00.00.01',
    event_id_bytes: [5, 2, 1, 2, 3, 0, 0, 1],
    producers: [],
    consumers: [],
    ambiguous_entries: [],
    name: 'Test Bowtie',
    tags: [],
    state: 'Planning',
    ...overrides,
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  mockLayers = [];
  mockVisible = null;
});

describe('TreeLeafRow.svelte', () => {
  describe('basic rendering', () => {
    it('displays the leaf name', () => {
      render(TreeLeafRow, { props: { leaf: makeLeaf({ name: 'Speed Limit' }) } });
      expect(screen.getByText('Speed Limit')).toBeInTheDocument();
    });

    it('displays "—" when value is null', () => {
      render(TreeLeafRow, { props: { leaf: makeLeaf({ value: null }) } });
      expect(screen.getByText('—')).toBeInTheDocument();
    });

    it('displays integer value', () => {
      const value: TreeConfigValue = { type: 'int', value: 42 };
      render(TreeLeafRow, { props: { leaf: makeLeaf({ value }) } });
      expect(screen.getByText('42')).toBeInTheDocument();
    });

    it('displays string value', () => {
      const value: TreeConfigValue = { type: 'string', value: 'Hello World' };
      render(TreeLeafRow, { props: { leaf: makeLeaf({ elementType: 'string', value }) } });
      expect(screen.getByText('Hello World')).toBeInTheDocument();
    });

    it('displays "(empty)" for empty string value', () => {
      const value: TreeConfigValue = { type: 'string', value: '' };
      render(TreeLeafRow, { props: { leaf: makeLeaf({ elementType: 'string', value }) } });
      expect(screen.getByText('(empty)')).toBeInTheDocument();
    });

    it('displays float value with precision', () => {
      const value: TreeConfigValue = { type: 'float', value: 3.14159 };
      render(TreeLeafRow, { props: { leaf: makeLeaf({ elementType: 'float', value }) } });
      expect(screen.getByText('3.14')).toBeInTheDocument();
    });

    it('displays event ID bytes in hex format', () => {
      const value: TreeConfigValue = { type: 'eventId', bytes: [5, 2, 1, 2, 3, 0, 0, 1], hex: '05.02.01.02.03.00.00.01' };
      render(TreeLeafRow, { props: { leaf: makeLeaf({ elementType: 'eventId', value }) } });
      expect(screen.getByText('05.02.01.02.03.00.00.01')).toBeInTheDocument();
    });

    it('displays "(not set)" for all-zero event ID', () => {
      const value: TreeConfigValue = { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0], hex: '00.00.00.00.00.00.00.00' };
      render(TreeLeafRow, { props: { leaf: makeLeaf({ elementType: 'eventId', value }) } });
      expect(screen.getByText('(not set)')).toBeInTheDocument();
    });
  });

  describe('enum value mapping', () => {
    it('maps int value to enum label when mapEntries exist', () => {
      const value: TreeConfigValue = { type: 'int', value: 2 };
      const leaf = makeLeaf({
        value,
        constraints: {
          min: 0,
          max: 3,
          defaultValue: null,
          mapEntries: [
            { value: 0, label: 'Off' },
            { value: 1, label: 'On' },
            { value: 2, label: 'Toggle' },
            { value: 3, label: 'Hold' },
          ],
        },
      });
      render(TreeLeafRow, { props: { leaf } });
      expect(screen.getByText('Toggle')).toBeInTheDocument();
    });

    it('falls back to raw number when no matching mapEntry', () => {
      const value: TreeConfigValue = { type: 'int', value: 99 };
      const leaf = makeLeaf({
        value,
        constraints: {
          min: 0,
          max: 3,
          defaultValue: null,
          mapEntries: [
            { value: 0, label: 'Off' },
            { value: 1, label: 'On' },
          ],
        },
      });
      render(TreeLeafRow, { props: { leaf } });
      expect(screen.getByText('99')).toBeInTheDocument();
    });
  });

  describe('inline descriptions', () => {
    it('shows short description inline by default (no toggle needed)', () => {
      render(TreeLeafRow, {
        props: { leaf: makeLeaf({ description: 'Short description' }) },
      });
      expect(screen.getByText('Short description')).toBeInTheDocument();
    });

    it('truncates long descriptions with expand button', () => {
      const longDesc = 'A'.repeat(130); // > 120 char threshold
      render(TreeLeafRow, {
        props: { leaf: makeLeaf({ description: longDesc }) },
      });
      // Should show truncated text (100 chars + "…")
      expect(screen.getByText(/^A{100}…$/)).toBeInTheDocument();
      expect(screen.getByRole('button', { name: /expand/i })).toBeInTheDocument();
    });

    it('expands truncated description when [+] clicked', async () => {
      const longDesc = 'B'.repeat(130);
      render(TreeLeafRow, {
        props: { leaf: makeLeaf({ description: longDesc }) },
      });
      const expandBtn = screen.getByRole('button', { name: /expand/i });
      await fireEvent.click(expandBtn);
      expect(screen.getByText(longDesc)).toBeInTheDocument();
    });

    it('does not show description when null', () => {
      render(TreeLeafRow, { props: { leaf: makeLeaf({ description: null }) } });
      // Only name + value, nothing else
      expect(screen.queryByText(/…/)).not.toBeInTheDocument();
    });
  });

  describe('event role display', () => {
    it('displays Producer role badge', () => {
      render(TreeLeafRow, {
        props: { leaf: makeLeaf({ eventRole: 'Producer' }) },
      });
      expect(screen.getByText('Producer')).toBeInTheDocument();
    });

    it('displays Consumer role badge', () => {
      render(TreeLeafRow, {
        props: { leaf: makeLeaf({ eventRole: 'Consumer' }) },
      });
      expect(screen.getByText('Consumer')).toBeInTheDocument();
    });

    it('does not show role section when eventRole is null', () => {
      render(TreeLeafRow, { props: { leaf: makeLeaf({ eventRole: null }) } });
      expect(screen.queryByText('Producer')).not.toBeInTheDocument();
      expect(screen.queryByText('Consumer')).not.toBeInTheDocument();
    });
  });

  describe('usedIn cross-reference', () => {
    it('shows navigable link when usedIn is provided', () => {
      const bowtie = makeBowtie({ name: 'Yard Entry' });
      render(TreeLeafRow, {
        props: { leaf: makeLeaf(), usedIn: bowtie },
      });
      expect(screen.getByRole('button', { name: /bowtie/i })).toBeInTheDocument();
    });

    it('navigates to bowties page when link clicked', async () => {
      const { bowtieFocusStore } = await import('$lib/stores/bowtieFocus.svelte');
      const bowtie = makeBowtie({ event_id_hex: '05.02.01.02.03.00.00.01' });
      render(TreeLeafRow, {
        props: { leaf: makeLeaf(), usedIn: bowtie },
      });
      const link = screen.getByRole('button', { name: /bowtie/i });
      await fireEvent.click(link);
      expect(bowtieFocusStore.focusBowtie).toHaveBeenCalledWith('05.02.01.02.03.00.00.01');
    });

    it('does not show link when usedIn is undefined', () => {
      render(TreeLeafRow, { props: { leaf: makeLeaf() } });
      expect(screen.queryByRole('button', { name: /bowtie/i })).not.toBeInTheDocument();
    });
  });

  // ─── T021: Editable string input ──────────────────────────────────────────

  describe('editable string input (T021)', () => {
    const NODE_ID = '05.01.01.01.03.00';

    it('renders text input for string-type leaf when nodeId is provided', () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: 'Hello' },
        size: 16,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('textbox');
      expect(input).toBeInTheDocument();
    });

    it('does NOT render text input without nodeId (read-only fallback)', () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: 'Hello' },
        size: 16,
      });
      render(TreeLeafRow, { props: { leaf } }); // no nodeId
      expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
      expect(screen.getByText('Hello')).toBeInTheDocument();
    });

    it('has maxlength equal to size - 1', () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: '' },
        size: 16,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('textbox');
      expect(input).toHaveAttribute('maxlength', '15');
    });

    it('calls configEditor.applyEdit when text is entered', async () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: 'old' },
        size: 16,
        address: 100,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('textbox');
      await fireEvent.input(input, { target: { value: 'new value' } });

      expect(mockApplyEdit).toHaveBeenCalledWith(editKeyForLeaf(NODE_ID, 253, 100), { type: 'string', value: 'new value' });
    });

    it('an edit only refreshes connector compatibility warnings, never stages a repair', async () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: 'old' },
        size: 16,
        address: 100,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      await fireEvent.input(screen.getByRole('textbox'), { target: { value: 'new value' } });

      expect(mockRefreshCompatibility).toHaveBeenCalledWith(NODE_ID);
    });

    it('renders single-line input for string leaf with size 64', () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: '' },
        size: 64,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.getByRole('textbox').tagName).toBe('INPUT');
    });

    it('renders multiline textarea for string leaf with size 65', () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: '' },
        size: 65,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.getByRole('textbox').tagName).toBe('TEXTAREA');
    });

    it('renders multiline textarea for size-256 string leaf and preserves the edit pipeline', async () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: 'old' },
        size: 256,
        address: 200,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const textarea = screen.getByRole('textbox');
      expect(textarea.tagName).toBe('TEXTAREA');

      await fireEvent.input(textarea, { target: { value: 'new value' } });

      expect(mockApplyEdit).toHaveBeenCalledWith(editKeyForLeaf(NODE_ID, 253, 200), { type: 'string', value: 'new value' });
    });

    it('rejects text over the byte limit even when within the character limit, and says why', async () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: '' },
        size: 8,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });

      // 4 characters, 8 UTF-8 bytes, limit 7
      await fireEvent.input(screen.getByRole('textbox'), { target: { value: 'éééé' } });

      expect(
        screen.getByText('Text too long (max 7 bytes; accented letters and symbols use more than one)'),
      ).toBeInTheDocument();
      expect(mockApplyEdit).not.toHaveBeenCalled();
    });

    it('renders single-line input for an unrelated short string leaf', () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: '' },
        size: 16,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.getByRole('textbox').tagName).toBe('INPUT');
    });
  });

  // ─── T022: Editable numeric input ─────────────────────────────────────────

  describe('editable numeric input (T022)', () => {
    const NODE_ID = '05.01.01.01.03.00';

    it('renders number input for int-type leaf without mapEntries when nodeId is provided', () => {
      const leaf = makeLeaf({
        elementType: 'int',
        value: { type: 'int', value: 5 },
        size: 1,
        constraints: { min: 0, max: 10, defaultValue: null, mapEntries: null },
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.getByRole('spinbutton')).toBeInTheDocument();
    });

    it('does NOT render number input for int with mapEntries (uses read-only display)', () => {
      const leaf = makeLeaf({
        elementType: 'int',
        value: { type: 'int', value: 1 },
        size: 1,
        constraints: {
          min: 0,
          max: 1,
          defaultValue: null,
          mapEntries: [{ value: 0, label: 'Off' }, { value: 1, label: 'On' }],
        },
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.queryByRole('spinbutton')).not.toBeInTheDocument();
      expect(screen.getByText('On')).toBeInTheDocument();
    });

    it('has min and max attributes from constraints', () => {
      const leaf = makeLeaf({
        elementType: 'int',
        value: { type: 'int', value: 5 },
        size: 2,
        constraints: { min: 0, max: 1000, defaultValue: null, mapEntries: null },
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('spinbutton');
      expect(input).toHaveAttribute('min', '0');
      expect(input).toHaveAttribute('max', '1000');
    });

    it('calls configEditor.applyEdit when a number is entered', async () => {
      const leaf = makeLeaf({
        elementType: 'int',
        value: { type: 'int', value: 0 },
        size: 1,
        address: 200,
        space: 253,
        constraints: { min: 0, max: 10, defaultValue: null, mapEntries: null },
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('spinbutton');
      await fireEvent.input(input, { target: { value: '7' } });

      expect(mockApplyEdit).toHaveBeenCalledWith(editKeyForLeaf(NODE_ID, 253, 200), { type: 'int', value: 7 });
    });
  });

  // ── T029: US2 — Dropdown select for int with mapEntries ────────────────────
  describe('T029: dropdown select for int field with mapEntries', () => {
    const NODE_ID = '05.01.01.01.03.00';
    it('renders a <select> when int field has mapEntries', () => {
      const leaf = makeLeaf({
        elementType: 'int',
        value: { type: 'int', value: 1 },
        size: 1,
        constraints: {
          min: 0, max: 1, defaultValue: null,
          mapEntries: [{ value: 0, label: 'Off' }, { value: 1, label: 'On' }],
        },
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.getByRole('combobox')).toBeInTheDocument();
    });

    it('populates select with option labels', () => {
      const leaf = makeLeaf({
        elementType: 'int',
        value: { type: 'int', value: 0 },
        size: 1,
        constraints: {
          min: 0, max: 2, defaultValue: null,
          mapEntries: [
            { value: 0, label: 'Slow' },
            { value: 1, label: 'Medium' },
            { value: 2, label: 'Fast' },
          ],
        },
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.getByRole('option', { name: 'Slow' })).toBeInTheDocument();
      expect(screen.getByRole('option', { name: 'Medium' })).toBeInTheDocument();
      expect(screen.getByRole('option', { name: 'Fast' })).toBeInTheDocument();
    });

    it('stores numeric value (not label text) on change', async () => {
      const leaf = makeLeaf({
        elementType: 'int',
        value: { type: 'int', value: 0 },
        size: 1,
        address: 300,
        space: 253,
        constraints: {
          min: 0, max: 1, defaultValue: null,
          mapEntries: [{ value: 0, label: 'Off' }, { value: 1, label: 'On' }],
        },
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const select = screen.getByRole('combobox');
      await fireEvent.change(select, { target: { value: '1' } });

      expect(mockApplyEdit).toHaveBeenCalledWith(editKeyForLeaf(NODE_ID, 253, 300), { type: 'int', value: 1 });
    });

    it('does NOT render a number input for int with mapEntries', () => {
      const leaf = makeLeaf({
        elementType: 'int',
        value: { type: 'int', value: 1 },
        size: 1,
        constraints: {
          min: 0, max: 1, defaultValue: null,
          mapEntries: [{ value: 0, label: 'Off' }, { value: 1, label: 'On' }],
        },
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.queryByRole('spinbutton')).not.toBeInTheDocument();
    });
  });

  // ── T029b: US2 — Float field editing ──────────────────────────────────────
  describe('T029b: float field input', () => {
    const NODE_ID = '05.01.01.01.03.00';
    it('renders a number input with step="any" for float fields', () => {
      const leaf = makeLeaf({
        elementType: 'float',
        value: { type: 'float', value: 3.14 },
        size: 4,
        constraints: null,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('spinbutton');
      expect(input).toHaveAttribute('step', 'any');
    });

    it('calls configEditor.applyEdit when float value entered', async () => {
      const leaf = makeLeaf({
        elementType: 'float',
        value: { type: 'float', value: 1.0 },
        size: 4,
        address: 400,
        space: 253,
        constraints: null,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('spinbutton');
      await fireEvent.input(input, { target: { value: '2.718' } });

      expect(mockApplyEdit).toHaveBeenCalledWith(editKeyForLeaf(NODE_ID, 253, 400), { type: 'float', value: 2.718 });
    });

    it('does not call configEditor.applyEdit for non-numeric float input', async () => {
      const leaf = makeLeaf({
        elementType: 'float',
        value: { type: 'float', value: 1.0 },
        size: 4,
        address: 401,
        space: 253,
        constraints: null,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('spinbutton');
      await fireEvent.input(input, { target: { value: 'abc' } });

      expect(mockApplyEdit).not.toHaveBeenCalled();
      expect(screen.getByRole('alert')).toBeInTheDocument();
    });

    it('applies min/max constraints from float constraints', () => {
      const leaf = makeLeaf({
        elementType: 'float',
        value: { type: 'float', value: 0.5 },
        size: 4,
        constraints: { min: 0, max: 10, defaultValue: null, mapEntries: null },
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('spinbutton');
      expect(input).toHaveAttribute('min', '0');
      expect(input).toHaveAttribute('max', '10');
    });
  });

  // ── T032: US3 — Event ID editing ──────────────────────────────────────────
  describe('T032: event ID field input', () => {
    const NODE_ID = '05.01.01.01.03.00';

    it('keeps a read-only event ID visible, selectable, and non-editable while writable event IDs remain editable', async () => {
      const eventValue: TreeConfigValue = {
        type: 'eventId',
        bytes: [5, 1, 1, 1, 22, 0, 0, 1],
        hex: '05.01.01.01.16.00.00.01',
      };
      const { unmount } = render(TreeLeafRow, {
        props: { leaf: makeLeaf({ elementType: 'eventId', value: eventValue, size: 8, readOnly: true }), nodeId: NODE_ID },
      });

      const readOnlyInput = screen.getByRole<HTMLInputElement>('textbox', { name: /test field/i });
      expect(readOnlyInput).toHaveAttribute('readonly');
      expect(readOnlyInput).not.toBeDisabled();
      expect(screen.getByText('Read-only')).toBeVisible();
      expect(readOnlyInput).toHaveValue(eventValue.hex);
      readOnlyInput.focus();
      readOnlyInput.select();
      expect(document.activeElement).toBe(readOnlyInput);
      expect(readOnlyInput.selectionStart).toBe(0);
      expect(readOnlyInput.selectionEnd).toBe(eventValue.hex.length);
      await fireEvent.input(readOnlyInput, { target: { value: '05.01.01.01.22.00.00.FF' } });
      expect(mockApplyEdit).not.toHaveBeenCalled();

      unmount();
      render(TreeLeafRow, {
        props: { leaf: makeLeaf({ elementType: 'eventId', value: eventValue, size: 8 }), nodeId: NODE_ID },
      });
      const writableInput = screen.getByRole('textbox', { name: /test field/i });
      expect(writableInput).not.toHaveAttribute('readonly');
      await fireEvent.input(writableInput, { target: { value: '05.01.01.01.22.00.00.FF' } });
      expect(mockApplyEdit).toHaveBeenCalled();
    });

    it('keeps a read-only event ID selectable without edits under overlapping restrictions while a writable restricted event ID stays disabled', async () => {
      const eventValue: TreeConfigValue = {
        type: 'eventId',
        bytes: [5, 1, 1, 1, 22, 0, 0, 1],
        hex: '05.01.01.01.16.00.00.01',
      };
      const connectorConstraintState = {
        slotId: 'mast-output',
        hidden: false,
        disabled: true,
        readOnly: true,
        allowedValues: null,
        deniedValues: [],
        explanations: [],
      };
      const { unmount } = render(TreeLeafRow, {
        props: {
          leaf: makeLeaf({ elementType: 'eventId', value: eventValue, size: 8, readOnly: true }),
          nodeId: NODE_ID,
          isNodeOffline: true,
          connectorConstraintState,
        },
      });

      const readOnlyInput = screen.getByRole<HTMLInputElement>('textbox', { name: /test field/i });
      expect(readOnlyInput).toHaveAttribute('readonly');
      expect(readOnlyInput).not.toBeDisabled();
      expect(readOnlyInput).toHaveValue(eventValue.hex);
      readOnlyInput.focus();
      readOnlyInput.select();
      expect(document.activeElement).toBe(readOnlyInput);
      expect(readOnlyInput.selectionStart).toBe(0);
      expect(readOnlyInput.selectionEnd).toBe(eventValue.hex.length);
      await fireEvent.input(readOnlyInput, { target: { value: '05.01.01.01.22.00.00.FF' } });
      expect(mockApplyEdit).not.toHaveBeenCalled();

      unmount();
      render(TreeLeafRow, {
        props: {
          leaf: makeLeaf({ elementType: 'eventId', value: eventValue, size: 8 }),
          nodeId: NODE_ID,
          isNodeOffline: true,
          connectorConstraintState,
        },
      });
      const disabledInput = screen.getByRole('textbox', { name: /test field/i });
      expect(disabledInput).toBeDisabled();
      await fireEvent.input(disabledInput, { target: { value: '05.01.01.01.22.00.00.FF' } });
      expect(mockApplyEdit).not.toHaveBeenCalled();
    });

    it('renders a text input for eventId fields when nodeId is provided', () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0], hex: '00.00.00.00.00.00.00.00' },
        size: 8,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.getByRole('textbox', { name: /test field/i })).toBeInTheDocument();
    });

    it('calls configEditor.applyEdit with parsed bytes when valid dotted-hex event ID entered', async () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0], hex: '00.00.00.00.00.00.00.00' },
        size: 8,
        address: 500,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('textbox', { name: /test field/i });
      await fireEvent.input(input, { target: { value: '05.01.01.01.22.00.00.FF' } });

      expect(mockApplyEdit).toHaveBeenCalledWith(
        editKeyForLeaf(NODE_ID, 253, 500),
        expect.objectContaining({ type: 'eventId', bytes: [0x05, 0x01, 0x01, 0x01, 0x22, 0x00, 0x00, 0xff] }),
      );
    });

    it('does not call configEditor.applyEdit for malformed event ID', async () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0], hex: '00.00.00.00.00.00.00.00' },
        size: 8,
        address: 501,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('textbox', { name: /test field/i });
      await fireEvent.input(input, { target: { value: 'not-a-valid-event-id' } });

      expect(mockApplyEdit).not.toHaveBeenCalled();
      expect(screen.getByRole('alert')).toBeInTheDocument();
    });

    it('does NOT render event ID text input when no nodeId provided', () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0], hex: '00.00.00.00.00.00.00.00' },
        size: 8,
      });
      // No nodeId — use default empty string
      render(TreeLeafRow, { props: { leaf } });
      // Should show read-only display instead
      expect(screen.getByText('(not set)')).toBeInTheDocument();
    });

    it('does not call configEditor.applyEdit when all-zero event ID is typed', async () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [5, 1, 1, 1, 22, 0, 0, 1], hex: '05.01.01.01.16.00.00.01' },
        size: 8,
        address: 502,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('textbox', { name: /test field/i });
      await fireEvent.input(input, { target: { value: '00.00.00.00.00.00.00.00' } });

      expect(mockApplyEdit).not.toHaveBeenCalled();
      expect(screen.getByRole('alert')).toBeInTheDocument();
      expect(screen.getByRole('alert').textContent).toContain('Event IDs starting with 00 are reserved placeholders');
    });

    it('accepts and writes FF.FF.FF.FF.FF.FF.FF.FF (empty slot)', async () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [5, 1, 1, 1, 22, 0, 0, 1], hex: '05.01.01.01.16.00.00.01' },
        size: 8,
        address: 503,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('textbox', { name: /test field/i });
      await fireEvent.input(input, { target: { value: 'FF.FF.FF.FF.FF.FF.FF.FF' } });

      expect(mockApplyEdit).toHaveBeenCalledWith(
        editKeyForLeaf(NODE_ID, 253, 503),
        expect.objectContaining({ type: 'eventId', bytes: [255, 255, 255, 255, 255, 255, 255, 255] }),
      );
      expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    });

    it('shows placeholder note on initial render when committed value is all-zero', () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0], hex: '00.00.00.00.00.00.00.00' },
        size: 8,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });

      expect(screen.getByRole('listitem')).toHaveClass('eventid-placeholder');
      expect(screen.getByRole('listitem')).not.toHaveClass('invalid');
      expect(screen.getByText(/Unconfigured placeholder/)).toBeInTheDocument();
    });

    it('shows placeholder note when committed value has leading-zero (e.g. TCS LT-50 00.00.00.00.00.00.00.FF)', () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0xFF], hex: '00.00.00.00.00.00.00.FF' },
        size: 8,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });

      expect(screen.getByRole('listitem')).toHaveClass('eventid-placeholder');
      expect(screen.getByRole('listitem')).not.toHaveClass('invalid');
      expect(screen.getByText(/Unconfigured placeholder/)).toBeInTheDocument();
    });

    it('does not call configEditor.applyEdit when leading-zero event ID is typed', async () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [5, 1, 1, 1, 22, 0, 0, 1], hex: '05.01.01.01.16.00.00.01' },
        size: 8,
        address: 502,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('textbox', { name: /test field/i });
      await fireEvent.input(input, { target: { value: '00.00.00.00.00.00.00.FF' } });

      expect(mockApplyEdit).not.toHaveBeenCalled();
      expect(screen.getByRole('alert')).toBeInTheDocument();
      expect(screen.getByRole('alert').textContent).toContain('Event IDs starting with 00 are reserved placeholders');
    });

    it('does not flag the row invalid on initial render when committed value is non-zero', () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [5, 1, 1, 1, 22, 0, 0, 1], hex: '05.01.01.01.16.00.00.01' },
        size: 8,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });

      expect(screen.getByRole('listitem')).not.toHaveClass('invalid');
      expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    });

    it('hides New Connection button when event ID is a placeholder', () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0xFF], hex: '00.00.00.00.00.00.00.FF' },
        size: 8,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.queryByRole('button', { name: /create connection/i })).not.toBeInTheDocument();
    });

    it('shows New Connection button when event ID is a valid non-placeholder', () => {
      const leaf = makeLeaf({
        elementType: 'eventId',
        value: { type: 'eventId', bytes: [5, 1, 1, 1, 22, 0, 0, 1], hex: '05.01.01.01.16.00.00.01' },
        size: 8,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      expect(screen.getByRole('button', { name: /create connection/i })).toBeInTheDocument();
    });
  });

  // ── T049: US6 — Input reverts to original value after discard ─────────────
  describe('T049: input shows original value when no pending edit in store', () => {
    const NODE_ID = '05.01.01.01.03.00';

    it('string input shows original leaf value when no pending edit exists', () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: 'Original Name' },
        size: 20,
        address: 100,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });

      const input = screen.getByRole('textbox', { name: /test field/i });
      expect(input).toHaveValue('Original Name');
    });

    it('int input shows original leaf value when no pending edit exists', () => {
      const leaf = makeLeaf({
        elementType: 'int',
        value: { type: 'int', value: 42 },
        size: 1,
        address: 200,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });

      const input = screen.getByRole('spinbutton', { name: /test field/i });
      expect(input).toHaveValue(42);
    });

    it('calls configEditor.applyEdit when user types in a string field', async () => {
      const leaf = makeLeaf({
        elementType: 'string',
        value: { type: 'string', value: 'Hello' },
        size: 20,
        address: 300,
        space: 253,
      });
      render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
      const input = screen.getByRole('textbox', { name: /test field/i });
      await fireEvent.input(input, { target: { value: 'World' } });

      expect(mockApplyEdit).toHaveBeenCalledWith(editKeyForLeaf(NODE_ID, 253, 300), { type: 'string', value: 'World' });
    });
  });
});

// ── Dirty / write-state display ───────────────────────────────────────────────

describe('dirty and write state display', () => {
  const NODE_ID = '05.01.01.01.03.00';

  it('applies dirty class when a draft layer exists', () => {
    mockLayers = [
      { type: 'draft', value: { type: 'int', value: 42 } },
      { type: 'baseline', value: { type: 'int', value: 0 } },
    ];
    mockVisible = { type: 'int', value: 42 };
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 0 },
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    expect(screen.getByRole('listitem')).toHaveClass('dirty');
  });

  it('does not apply dirty class when no draft layer exists', () => {
    const leaf = makeLeaf({
      value: { type: 'int', value: 0 },
    });
    render(TreeLeafRow, { props: { leaf } });
    expect(screen.getByRole('listitem')).not.toHaveClass('dirty');
  });

  it('shows draft value in input instead of original committed value', () => {
    mockLayers = [
      { type: 'draft', value: { type: 'int', value: 55 } },
      { type: 'baseline', value: { type: 'int', value: 0 } },
    ];
    mockVisible = { type: 'int', value: 55 };
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 0 },
      constraints: { min: 0, max: 100, defaultValue: null, mapEntries: null },
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    expect(screen.getByRole('spinbutton')).toHaveValue(55);
  });
});

// ── Read from node (Spec 022 S4) ──────────────────────────────────────────────

describe('field changed by a re-read', () => {
  const NODE_ID = '05.01.01.01.03.00';

  afterEach(() => capturedChangesStore.clear());

  it('shows the amber marker and the from -> to message, with no Revert button', () => {
    capturedChangesStore.recordStaged(NODE_ID, [{ space: 253, address: 0, oldValue: '5' }]);
    mockLayers = [{ type: 'baseline', value: { type: 'int', value: 9 } }];
    mockVisible = { type: 'int', value: 9 };
    const leaf = makeLeaf({ value: { type: 'int', value: 9 } });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    const msg = screen.getByRole('status');
    expect(msg).toHaveTextContent('Read from node: 5 → 9');
    expect(msg).toHaveAttribute('title', 'Changed on the node. Save keeps it; Discard restores 5.');
    expect(screen.getByRole('listitem')).toHaveClass('dirty');
    expect(screen.queryByRole('button', { name: /revert/i })).toBeNull();
  });

  it('shows nothing for a field the re-read did not change', () => {
    mockLayers = [{ type: 'baseline', value: { type: 'int', value: 9 } }];
    const leaf = makeLeaf({ value: { type: 'int', value: 9 } });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    expect(screen.queryByText(/Read from node/)).toBeNull();
    expect(screen.getByRole('listitem')).not.toHaveClass('dirty');
  });
});

// ── Channel mismatch (Spec 022 S6) ────────────────────────────────────────────

describe('field that does not match the board', () => {
  const NODE_ID = '05.01.01.01.03.00';
  const mismatch = {
    nodeKey: '050101010300', path: 'seg:0/elem:0', space: 253, offset: '0x00000000',
    elementPath: ['seg:0', 'elem:0'], kind: 'valueBreaksRule' as const, effectiveValue: '9',
    rule: { kind: 'fixed' as const, value: '5' },
    owner: { kind: 'channel' as const, channelId: 'ch-1', name: 'Yard Lamp', style: 'output' },
    restoreValue: '5', resolutions: ['restore' as const], explanations: ['Output must stay at 5'],
  };

  beforeEach(() => { mockLayers = []; mockVisible = null; });
  afterEach(() => { capturedChangesStore.clear(); mismatchesStore.reset(); });

  it('shows the expected value with the explanation as tooltip, without the amber unsaved styling', () => {
    mismatchesStore.replace({ mismatches: [mismatch], unchecked: [], pinClashes: [] }, 1);
    mockLayers = [{ type: 'baseline', value: { type: 'int', value: 9 } }];
    render(TreeLeafRow, { props: { leaf: makeLeaf({ value: { type: 'int', value: 9 } }), nodeId: NODE_ID } });
    const chip = screen.getByText("Doesn't match the board: expected 5");
    expect(chip).toHaveAttribute('title', 'Output must stay at 5');
    expect(screen.getByRole('listitem')).not.toHaveClass('dirty');
  });

  it('Restore beside the chip restores the mismatch through the orchestrator', async () => {
    mismatchesStore.replace({ mismatches: [mismatch], unchecked: [], pinClashes: [] }, 1);
    mockLayers = [{ type: 'baseline', value: { type: 'int', value: 9 } }];
    render(TreeLeafRow, { props: { leaf: makeLeaf({ value: { type: 'int', value: 9 } }), nodeId: NODE_ID } });
    await fireEvent.click(screen.getByRole('button', { name: 'Restore' }));
    expect(restoreMismatchMock).toHaveBeenCalledWith(mismatch);
  });

  it('has no Restore when the mismatch does not offer restore', () => {
    mismatchesStore.replace({ mismatches: [{ ...mismatch, restoreValue: null, resolutions: ['changeSetup' as const] }], unchecked: [], pinClashes: [] }, 1);
    mockLayers = [{ type: 'baseline', value: { type: 'int', value: 9 } }];
    render(TreeLeafRow, { props: { leaf: makeLeaf({ value: { type: 'int', value: 9 } }), nodeId: NODE_ID } });
    expect(screen.getByText("Doesn't match the board: expected 5")).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Restore' })).toBeNull();
  });

  it('disables Restore with the re-read tooltip while any re-read runs', async () => {
    mismatchesStore.replace({ mismatches: [mismatch], unchecked: [], pinClashes: [] }, 1);
    nodeRereadStore.start('020157000009', 'r1');
    try {
      mockLayers = [{ type: 'baseline', value: { type: 'int', value: 9 } }];
      render(TreeLeafRow, { props: { leaf: makeLeaf({ value: { type: 'int', value: 9 } }), nodeId: NODE_ID } });
      const button = screen.getByRole('button', { name: 'Restore' });
      expect(button).toBeDisabled();
      expect(button).toHaveAttribute('title', 'Configuration re-read in progress');
    } finally {
      nodeRereadStore.resetForNewLayout();
    }
  });

  it('shows no chip when the field matches', () => {
    render(TreeLeafRow, { props: { leaf: makeLeaf({ value: { type: 'int', value: 5 } }), nodeId: NODE_ID } });
    expect(screen.queryByText(/Doesn't match the board/)).toBeNull();
  });

  it('shows both chips beside each other when the re-read changed the field and it mismatches', () => {
    mismatchesStore.replace({ mismatches: [mismatch], unchecked: [], pinClashes: [] }, 1);
    capturedChangesStore.recordStaged(NODE_ID, [{ space: 253, address: 0, oldValue: '5' }]);
    mockLayers = [{ type: 'baseline', value: { type: 'int', value: 9 } }];
    mockVisible = { type: 'int', value: 9 };
    render(TreeLeafRow, { props: { leaf: makeLeaf({ value: { type: 'int', value: 9 } }), nodeId: NODE_ID } });
    expect(screen.getByText('Read from node: 5 → 9')).toBeInTheDocument();
    expect(screen.getByText("Doesn't match the board: expected 5")).toBeInTheDocument();
  });
});

// ── T040: US5 — Action element trigger button ─────────────────────────────────

describe('T040: action element trigger button', () => {
  const NODE_ID = '05.01.01.01.03.00';

  it('renders a button for action-type leaf when nodeId provided', () => {
    const leaf = makeLeaf({ elementType: 'action', size: 1 });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    expect(screen.getByRole('button')).toBeInTheDocument();
  });

  it('shows leaf.buttonText on the button when set', () => {
    const leaf = makeLeaf({ elementType: 'action', size: 1, buttonText: 'Reset Now' });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    expect(screen.getByRole('button', { name: /reset now/i })).toBeInTheDocument();
  });

  it('falls back to "Trigger" when buttonText is not set', () => {
    const leaf = makeLeaf({ elementType: 'action', size: 1 });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    // The button uses aria-label for the accessible name (leaf name), so match by text content
    const btn = screen.getByRole('button');
    expect(btn).toBeInTheDocument();
    expect(btn).toHaveTextContent('Trigger');
  });

  it('does NOT render action button without nodeId (read-only fallback)', () => {
    const leaf = makeLeaf({ elementType: 'action', size: 1 });
    render(TreeLeafRow, { props: { leaf } }); // no nodeId
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });

  it('calls triggerAction when button is clicked (no dialog)', async () => {
    const leaf = makeLeaf({
      elementType: 'action', size: 1,
      address: 100, space: 253,
      actionValue: 255,
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    await fireEvent.click(screen.getByRole('button'));
    expect(triggerAction).toHaveBeenCalledWith(NODE_ID, 253, 100, 1, 255);
  });

  it('does not call triggerAction when dialog is cancelled', async () => {
    const confirmSpy = vi.spyOn(window, 'confirm').mockReturnValue(false);
    const leaf = makeLeaf({
      elementType: 'action', size: 1,
      address: 100, space: 253,
      dialogText: 'Are you sure?',
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    await fireEvent.click(screen.getByRole('button'));
    expect(confirmSpy).toHaveBeenCalledWith('Are you sure?');
    expect(triggerAction).not.toHaveBeenCalled();
    confirmSpy.mockRestore();
  });

  it('calls triggerAction when dialog is confirmed', async () => {
    const confirmSpy = vi.spyOn(window, 'confirm').mockReturnValue(true);
    const leaf = makeLeaf({
      elementType: 'action', size: 1,
      address: 200, space: 253,
      dialogText: 'Confirm?',
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    await fireEvent.click(screen.getByRole('button'));
    expect(triggerAction).toHaveBeenCalled();
    confirmSpy.mockRestore();
  });

  it('action button is disabled when isNodeOffline is true', () => {
    const leaf = makeLeaf({ elementType: 'action', size: 1 });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID, isNodeOffline: true } });
    expect(screen.getByRole('button')).toBeDisabled();
  });
});

// ── T041: Slider hint — range input ──────────────────────────────────────────

describe('T041: int field with slider hint', () => {
  const NODE_ID = '05.01.01.01.03.00';

  it('renders a range input (not spinbutton) for int with hintSlider', () => {
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 5 },
      size: 1,
      constraints: { min: 0, max: 10, defaultValue: null, mapEntries: null },
      hintSlider: { immediate: false, tickSpacing: 1, showValue: false },
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    const slider = screen.getByRole('slider');
    expect(slider).toBeInTheDocument();
    expect(screen.queryByRole('spinbutton')).not.toBeInTheDocument();
  });

  it('shows the current value label when showValue is true', () => {
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 7 },
      size: 1,
      constraints: { min: 0, max: 10, defaultValue: null, mapEntries: null },
      hintSlider: { immediate: false, tickSpacing: 1, showValue: true },
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    // The slider value label should show the current numeric value
    expect(screen.getByText('7')).toBeInTheDocument();
  });

  it('preserves an initial value above the native range default maximum', () => {
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 197 },
      size: 1,
      constraints: { min: 0, max: 255, defaultValue: null, mapEntries: null },
      hintSlider: { immediate: false, tickSpacing: 1, showValue: true },
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });

    const slider = screen.getByRole('slider') as HTMLInputElement;
    expect(screen.getByText('197')).toBeInTheDocument();
    expect(slider.value).toBe('197');
    expect(slider.min).toBe('0');
    expect(slider.max).toBe('255');
  });

  it('does not show value label when showValue is false', () => {
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 7 },
      size: 1,
      constraints: { min: 0, max: 10, defaultValue: null, mapEntries: null },
      hintSlider: { immediate: false, tickSpacing: 1, showValue: false },
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    // No .slider-value span should be present
    expect(document.querySelector('.slider-value')).not.toBeInTheDocument();
  });

  it('calls configEditor.applyEdit on change when immediate is false', async () => {
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 5 },
      size: 1,
      address: 50,
      space: 253,
      constraints: { min: 0, max: 10, defaultValue: null, mapEntries: null },
      hintSlider: { immediate: false, tickSpacing: 1, showValue: false },
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    const slider = screen.getByRole('slider');
    await fireEvent.change(slider, { target: { value: '8' } });
    expect(mockApplyEdit).toHaveBeenCalledWith(editKeyForLeaf(NODE_ID, 253, 50), { type: 'int', value: 8 });
  });
});

// ── T042: Radio hint — radio buttons for int with map ────────────────────────

describe('T042: int field with radio button hint', () => {
  const NODE_ID = '05.01.01.01.03.00';

  it('renders radio inputs (not combobox) for int with hintRadio + mapEntries', () => {
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 0 },
      size: 1,
      constraints: {
        min: 0, max: 1, defaultValue: null,
        mapEntries: [{ value: 0, label: 'Off' }, { value: 1, label: 'On' }],
      },
      hintRadio: true,
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    expect(screen.getAllByRole('radio')).toHaveLength(2);
    expect(screen.queryByRole('combobox')).not.toBeInTheDocument();
  });

  it('shows map labels as radio button labels', () => {
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 0 },
      size: 1,
      constraints: {
        min: 0, max: 2, defaultValue: null,
        mapEntries: [
          { value: 0, label: 'Slow' },
          { value: 1, label: 'Medium' },
          { value: 2, label: 'Fast' },
        ],
      },
      hintRadio: true,
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    expect(screen.getByLabelText('Slow')).toBeInTheDocument();
    expect(screen.getByLabelText('Medium')).toBeInTheDocument();
    expect(screen.getByLabelText('Fast')).toBeInTheDocument();
  });

  it('calls configEditor.applyEdit with numeric value when radio is changed', async () => {
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 0 },
      size: 1,
      address: 300,
      space: 253,
      constraints: {
        min: 0, max: 1, defaultValue: null,
        mapEntries: [{ value: 0, label: 'Off' }, { value: 1, label: 'On' }],
      },
      hintRadio: true,
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    const onRadio = screen.getByLabelText('On');
    await fireEvent.change(onRadio, { target: { value: '1' } });
    expect(mockApplyEdit).toHaveBeenCalledWith(editKeyForLeaf(NODE_ID, 253, 300), { type: 'int', value: 1 });
  });
});

// ── T043: Reserved value in dropdown ─────────────────────────────────────────

describe('T043: reserved value option in dropdown select', () => {
  const NODE_ID = '05.01.01.01.03.00';

  it('shows disabled (Reserved: N) option when current value is not in mapEntries', () => {
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 99 }, // 99 not in map
      size: 1,
      constraints: {
        min: 0, max: 2, defaultValue: null,
        mapEntries: [
          { value: 0, label: 'Off' },
          { value: 1, label: 'On' },
          { value: 2, label: 'Auto' },
        ],
      },
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    const reservedOpt = screen.getByRole('option', { name: '(Reserved: 99)' });
    expect(reservedOpt).toBeInTheDocument();
    expect(reservedOpt).toBeDisabled();
  });

  it('does NOT show reserved option when current value is in mapEntries', () => {
    const leaf = makeLeaf({
      elementType: 'int',
      value: { type: 'int', value: 1 }, // 1 IS in map
      size: 1,
      constraints: {
        min: 0, max: 1, defaultValue: null,
        mapEntries: [{ value: 0, label: 'Off' }, { value: 1, label: 'On' }],
      },
    });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    expect(screen.queryByRole('option', { name: /reserved/i })).not.toBeInTheDocument();
  });

  it('shows the filtered-out current enum label without a warning when a compatible replacement exists', () => {
    const leaf = makeLeaf({
      name: 'Input Function',
      elementType: 'int',
      value: { type: 'int', value: 1 },
      size: 1,
      constraints: {
        min: 0, max: 8, defaultValue: null,
        mapEntries: [
          { value: 0, label: 'Disabled' },
          { value: 1, label: 'Active Hi' },
          { value: 5, label: 'Sample Hi' },
        ],
      },
    });

    render(TreeLeafRow, {
      props: {
        leaf,
        nodeId: NODE_ID,
        connectorConstraintState: {
          slotId: 'connector-a',
          hidden: false,
          disabled: false,
          readOnly: false,
          allowedValues: [0, 5],
          deniedValues: [],
          explanations: [],
        },
      },
    });

    const incompatibleOpt = screen.getByRole('option', { name: 'Active Hi' });
    expect(incompatibleOpt).toBeInTheDocument();
    expect(incompatibleOpt).toBeDisabled();
    expect(screen.getByRole('combobox', { name: 'Input Function' })).toHaveValue('1');
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
  });

  it('shows the incompatibility warning for constrained numeric inputs when no compatible value exists', () => {
    const leaf = makeLeaf({
      name: 'Pulse Width',
      elementType: 'int',
      value: { type: 'int', value: 3 },
      size: 1,
      constraints: {
        min: 0,
        max: 8,
        defaultValue: null,
        mapEntries: null,
      },
    });

    render(TreeLeafRow, {
      props: {
        leaf,
        nodeId: NODE_ID,
        connectorConstraintState: {
          slotId: 'connector-a',
          hidden: false,
          disabled: false,
          readOnly: false,
          allowedValues: ['Missing Value'],
          deniedValues: [],
          explanations: [],
        },
      },
    });

    expect(screen.getByRole('spinbutton', { name: 'Pulse Width' })).toHaveValue(3);
    expect(screen.getByRole('status')).toHaveTextContent(
      'Current value is incompatible with selected daughterboard',
    );
  });
});


// === S8.5 / T10: placeholder eventid — disabled field with role badge ===
describe('T10 placeholder eventid field', () => {
  it('renders a disabled eventid input (not a badge) when nodeId is a placeholder key', () => {
    const leaf = makeLeaf({
      elementType: 'eventId',
      value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0], hex: '00.00.00.00.00.00.00.00' },
      size: 8,
    });
    render(TreeLeafRow, { props: { leaf, nodeId: 'placeholder:abcd-1234' } });
    // EventId input IS rendered (same as a real board)
    const input = screen.getByRole('textbox', { name: /test field/i });
    expect(input).toBeInTheDocument();
    // But it is disabled
    expect(input).toBeDisabled();
    // No badge text
    expect(screen.queryByText(/Placeholder eventid/i)).not.toBeInTheDocument();
  });

  it('does not show "New Connection" button for placeholder eventid fields', () => {
    const leaf = makeLeaf({
      elementType: 'eventId',
      value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0], hex: '00.00.00.00.00.00.00.00' },
      size: 8,
    });
    render(TreeLeafRow, { props: { leaf, nodeId: 'placeholder:abcd-1234' } });
    expect(screen.queryByRole('button', { name: /new connection/i })).not.toBeInTheDocument();
  });

  it('does not show "Unconfigured placeholder" warning for placeholder eventid fields', () => {
    const leaf = makeLeaf({
      elementType: 'eventId',
      value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0], hex: '00.00.00.00.00.00.00.00' },
      size: 8,
    });
    render(TreeLeafRow, { props: { leaf, nodeId: 'placeholder:abcd-1234' } });
    expect(screen.queryByText(/Unconfigured placeholder/i)).not.toBeInTheDocument();
  });

  it('renders the normal editable eventid editor for non-placeholder nodeIds', () => {
    const leaf = makeLeaf({
      elementType: 'eventId',
      value: { type: 'eventId', bytes: [0, 0, 0, 0, 0, 0, 0, 0], hex: '00.00.00.00.00.00.00.00' },
      size: 8,
    });
    render(TreeLeafRow, { props: { leaf, nodeId: '05.01.01.01.03.00' } });
    const input = screen.getByRole('textbox', { name: /test field/i });
    expect(input).toBeInTheDocument();
    expect(input).not.toBeDisabled();
  });
});

describe('TreeLeafRow — unknown CDI element', () => {
  it('shows the name and a not-supported notice with no way to edit', () => {
    const leaf = makeLeaf({
      name: 'Future Setting',
      elementType: 'unknown',
      size: 3,
      readOnly: true,
    });
    render(TreeLeafRow, { props: { leaf, nodeId: '05.01.01.01.03.00' } });

    expect(screen.getByText('Future Setting')).toBeInTheDocument();
    expect(
      screen.getByText('Not supported by this version of Bowties. A newer version may be needed.'),
    ).toBeInTheDocument();
    const row = screen.getByRole('listitem');
    expect(row.querySelector('input, textarea, select, button')).toBeNull();
    expect(screen.queryByText('—')).not.toBeInTheDocument();
  });
});

describe('value kept out of the layout, with no reading', () => {
  const NODE_ID = '05.01.01.01.03.00';
  const mapEntries = { min: null, max: null, defaultValue: null, mapEntries: [{ value: 0, label: 'Off' }, { value: 1, label: 'On' }] };
  const kinds: [string, Partial<LeafConfigNode>][] = [
    ['int', { elementType: 'int' }],
    ['float', { elementType: 'float', size: 4 }],
    ['string', { elementType: 'string', size: 32 }],
    ['map-entry int', { elementType: 'int', constraints: mapEntries }],
    ['eventId', { elementType: 'eventId', size: 8 }],
  ];

  it.each(kinds)('shows only a short text for an unread %s field', (_kind, overrides) => {
    const leaf = makeLeaf({ ...overrides, name: 'Track Voltage', description: 'Voltage on the track', readOnly: true, excludedFromLayout: true });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    const row = screen.getByRole('listitem');
    expect(row.querySelector('input, textarea, select, .field-value')).toBeNull();
    expect(screen.getByText('Live value, not saved in the layout. Read the board to see it.')).toBeInTheDocument();
    expect(screen.getByText('Track Voltage')).toBeInTheDocument();
    expect(screen.getByText('Voltage on the track')).toBeInTheDocument();
  });

  it('does not ask for a read while the board is offline', () => {
    const leaf = makeLeaf({ readOnly: true, excludedFromLayout: true });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID, isNodeOffline: true } });
    expect(screen.getByText('Live value, not saved in the layout')).toBeInTheDocument();
    expect(screen.getByRole('listitem').querySelector('input')).toBeNull();
  });

  it('renders the reading as a read-only field when there is one', () => {
    const leaf = makeLeaf({ readOnly: true, excludedFromLayout: true, value: { type: 'int', value: 14 } });
    render(TreeLeafRow, { props: { leaf, nodeId: NODE_ID } });
    expect(screen.getByRole('spinbutton')).toHaveValue(14);
    expect(screen.getByRole('spinbutton')).toBeDisabled();
    expect(screen.queryByText(/Live value/)).not.toBeInTheDocument();
  });
});
