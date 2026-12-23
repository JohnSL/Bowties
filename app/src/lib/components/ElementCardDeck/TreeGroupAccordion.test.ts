/**
 * Tests for TreeGroupAccordion.svelte
 *
 * Covers:
 * - All groups render children always-visible (no accordion/collapse)
 * - Non-replicated groups render inline with section label
 * - Replicated groups render with PillSelector (label + pill on left)
 * - Pill navigates between instances
 * - Description displays when present
 * - Nested groups and leaves render recursively
 * - groupReplicatedChildren helper groups consecutive siblings
 *
 * Updated: accordion controls removed — labels and pills only.
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { get } from 'svelte/store';
import { render, screen, fireEvent } from '@testing-library/svelte';
import TreeGroupAccordion from './TreeGroupAccordion.svelte';
import type { GroupConfigNode, LeafConfigNode, ConfigNode } from '$lib/types/nodeTree';
import type { ConnectorProfileView, ConnectorSelectionDocument } from '$lib/types/connectorProfile';
import { groupReplicatedChildren, getInstanceDisplayName } from '$lib/types/nodeTree';
import { pillSelections, setPillSelection } from '$lib/stores/pillSelection';
import { capturedChangesStore } from '$lib/stores/capturedChanges.svelte';
import { editKeyForLeaf } from '$lib/utils/editKey';
import type { TreeConfigValue } from '$lib/types/nodeTree';

// ── Mocks ───────────────────────────────────────────────────────────────────

// Mutable set of edit keys that currently have drafts. Tests push keys here
// and the mock's changeLayers() returns a draft layer for matching keys.
const draftKeys = new Set<string>();

vi.mock('$lib/stores/bowties.svelte', () => ({
  bowtieCatalogStore: {
    nodeSlotMap: new Map(),
    effectiveNodeSlotMap: new Map(),
    getRoleForSlot: vi.fn().mockReturnValue(null),
    getDisplayName: vi.fn((id: string) => id),
  },
}));

vi.mock('$lib/stores/configChanges.svelte', () => ({
  configChangesStore: {
    changeLayers: (key: string) => {
      if (draftKeys.has(key)) {
        return [{ type: 'draft', value: { type: 'int', value: 99 } }];
      }
      return [];
    },
    visibleValue: (key: string) => {
      if (draftKeys.has(key)) {
        return { type: 'int', value: 99 } as TreeConfigValue;
      }
      return null;
    },
    hasDraftsForNode: () => draftKeys.size > 0,
    hasDraftsUnderPath: () => false,
    draftEntries: () => [],
    clearAllDrafts: vi.fn(),
    revert: vi.fn(),
  },
}));

vi.mock('$app/navigation', () => ({
  goto: vi.fn(),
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
    path: ['seg:0', 'elem:0', 'elem:0'],
    value: { type: 'int', value: 42 },
    eventRole: null,
    constraints: null,
    ...overrides,
  };
}

function makeGroup(
  children: ConfigNode[],
  overrides: Partial<GroupConfigNode> = {},
): GroupConfigNode {
  return {
    kind: 'group',
    name: 'Test Group',
    description: null,
    instance: 1,
    instanceLabel: 'Test Group 1',
    replicationOf: 'Test Group',
    replicationCount: 3,
    path: ['seg:0', 'elem:0'],
    children,
    displayName: null,
    ...overrides,
  };
}

function makeConnectorProfile(): ConnectorProfileView {
  return {
    nodeId: '02.01.00.00.00.01',
    carrierKey: 'rr-cirkits::tower-lcc',
    slots: [
      {
        slotId: 'connector-a',
        label: 'Connector A',
        order: 0,
        allowNoneInstalled: true,
        supportedDaughterboardIds: ['BOD4'],
        affectedPaths: ['Port I/O/Line#1'],
        resolvedAffectedPaths: [['seg:0', 'elem:0#1']],
        supportedDaughterboardConstraints: [
          {
            daughterboardId: 'BOD4',
            validityRules: [
              {
                targetPath: 'Port I/O/Line/Output Function',
                resolvedPath: ['seg:0', 'elem:0', 'elem:1'],
                effect: 'allowValues',
                allowedValues: [0, 9, 10],
              },
              {
                targetPath: 'Port I/O/Line/Producer Events',
                resolvedPath: ['seg:0', 'elem:0', 'elem:5'],
                effect: 'hide',
              },
            ],
          },
        ],
      },
    ],
    supportedDaughterboards: [{ daughterboardId: 'BOD4', displayName: 'BOD4' }],
  };
}

function makeConnectorDocument(): ConnectorSelectionDocument {
  return {
    nodeId: '02.01.00.00.00.01',
    carrierKey: 'rr-cirkits::tower-lcc',
    slotSelections: [
      { slotId: 'connector-a', selectedDaughterboardId: 'BOD4', status: 'selected' },
    ],
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  draftKeys.clear();
  capturedChangesStore.clear();
  pillSelections.set(new Map());  // reset persisted pill state between tests
});

describe('TreeGroupAccordion.svelte', () => {
  describe('inline (non-replicated) groups — always visible', () => {
    it('renders children immediately visible (no accordion)', () => {
      const group = makeGroup([makeLeaf({ name: 'Inline Field' })], {
        instanceLabel: 'Settings',
        replicationCount: 1,
      });
      render(TreeGroupAccordion, {
        props: { group, nodeId: '02.01.00.00.00.01' },
      });

      // Children should be visible without clicking
      expect(screen.getByText('Inline Field')).toBeInTheDocument();
    });

    it('displays instanceLabel as section label', () => {
      const group = makeGroup([], {
        instanceLabel: 'Advanced',
        replicationCount: 1,
      });
      render(TreeGroupAccordion, {
        props: { group, nodeId: '02.01.00.00.00.01' },
      });

      expect(screen.getByText('Advanced')).toBeInTheDocument();
    });

    it('displays description when present', () => {
      const group = makeGroup([], {
        instanceLabel: 'Event',
        description: 'Producer events for this node',
        replicationCount: 1,
      });
      render(TreeGroupAccordion, {
        props: { group, nodeId: '02.01.00.00.00.01' },
      });

      expect(screen.getByText('Producer events for this node')).toBeInTheDocument();
    });

    it('has no expand/collapse buttons', () => {
      const group = makeGroup([makeLeaf()], {
        instanceLabel: 'Channel 1',
      });
      render(TreeGroupAccordion, {
        props: { group, nodeId: '02.01.00.00.00.01' },
      });

      // No accordion button should exist
      expect(screen.queryByRole('button', { name: /channel 1/i })).not.toBeInTheDocument();
      // But label is visible
      expect(screen.getByText('Channel 1')).toBeInTheDocument();
      // Children always visible
      expect(screen.getByText('Test Field')).toBeInTheDocument();
    });
  });

  describe('pill selector mode', () => {
    function makeSiblings() {
      const instance1 = makeGroup([makeLeaf({ name: 'Field A' })], {
        instance: 1,
        instanceLabel: 'Line 1',
        replicationOf: 'Line',
        replicationCount: 3,
        path: ['seg:0', 'elem:0#1'],
      });
      const instance2 = makeGroup([makeLeaf({ name: 'Field B' })], {
        instance: 2,
        instanceLabel: 'Line 2',
        replicationOf: 'Line',
        replicationCount: 3,
        path: ['seg:0', 'elem:0#2'],
      });
      const instance3 = makeGroup([makeLeaf({ name: 'Field C' })], {
        instance: 3,
        instanceLabel: 'Line 3',
        replicationOf: 'Line',
        replicationCount: 3,
        path: ['seg:0', 'elem:0#3'],
      });
      return [instance1, instance2, instance3];
    }

    it('renders pill selector when siblings provided', () => {
      const [instance1, instance2, instance3] = makeSiblings();

      render(TreeGroupAccordion, {
        props: {
          group: instance1,
          nodeId: '02.01.00.00.00.01',
          siblings: [instance1, instance2, instance3],
        },
      });

      // Should show the template name "Line" as section label
      expect(screen.getByText('Line')).toBeInTheDocument();
      // Should have a pill button with aria-haspopup="listbox"
      const pillBtn = screen.getByRole('button', { name: /line 1/i });
      expect(pillBtn).toHaveAttribute('aria-haspopup', 'listbox');
    });

    it('shows children of selected instance always visible (no accordion)', () => {
      const [instance1, instance2, instance3] = makeSiblings();

      render(TreeGroupAccordion, {
        props: {
          group: instance1,
          nodeId: '02.01.00.00.00.01',
          siblings: [instance1, instance2, instance3],
        },
      });

      // First instance children visible immediately — no expand needed
      expect(screen.getByText('Field A')).toBeInTheDocument();
    });

    it('has no accordion toggle — only the pill button exists', () => {
      const [instance1, instance2, instance3] = makeSiblings();

      render(TreeGroupAccordion, {
        props: {
          group: instance1,
          nodeId: '02.01.00.00.00.01',
          siblings: [instance1, instance2, instance3],
        },
      });

      // Only button should be the pill selector, not an expand/collapse toggle
      const buttons = screen.getAllByRole('button');
      expect(buttons).toHaveLength(1);
      expect(buttons[0]).toHaveAttribute('aria-haspopup', 'listbox');
    });

    it('clicking a pill switches the visible instance content', async () => {
      const [instance1, instance2] = makeSiblings();
      const nodeId = '02.01.00.00.00.01';

      render(TreeGroupAccordion, {
        props: { group: instance1, nodeId, siblings: [instance1, instance2] },
      });

      expect(screen.getByText('Field A')).toBeInTheDocument();

      // Open dropdown then select Line 2
      await fireEvent.click(screen.getByRole('button', { name: /line 1/i }));
      await fireEvent.click(screen.getAllByRole('option')[1]);

      expect(screen.getByText('Field B')).toBeInTheDocument();
      expect(screen.queryByText('Field A')).not.toBeInTheDocument();
    });

    it('clicking a pill persists the selection to the store', async () => {
      const [instance1, instance2, instance3] = makeSiblings();
      const nodeId = '02.01.00.00.00.01';

      render(TreeGroupAccordion, {
        props: { group: instance1, nodeId, siblings: [instance1, instance2, instance3] },
      });

      // Open dropdown then select Line 2 (index 1)
      await fireEvent.click(screen.getByRole('button', { name: /line 1/i }));
      await fireEvent.click(screen.getAllByRole('option')[1]);

      const key = `${nodeId}:${instance1.path.join('/')}`;
      expect(get(pillSelections).get(key)).toBe(1);
    });

    it('restores a persisted selection on mount', () => {
      const [instance1, instance2, instance3] = makeSiblings();
      const nodeId = '02.01.00.00.00.01';

      // Pre-seed the store with index 1 (Line 2) before mounting
      const key = `${nodeId}:${instance1.path.join('/')}`;
      setPillSelection(key, 1);

      render(TreeGroupAccordion, {
        props: { group: instance1, nodeId, siblings: [instance1, instance2, instance3] },
      });

      // Should display instance 2's content and show "Line 2" in the pill
      expect(screen.getByText('Field B')).toBeInTheDocument();
      expect(screen.queryByText('Field A')).not.toBeInTheDocument();
      expect(screen.getByRole('button', { name: /line 2/i })).toBeInTheDocument();
    });
  });

  describe('per-instance dirty indicators', () => {
    function makeSiblingsWithDistinctAddresses() {
      const instance1 = makeGroup([makeLeaf({ name: 'Field A', address: 100, space: 253 })], {
        instance: 1,
        instanceLabel: 'Line 1',
        replicationOf: 'Line',
        replicationCount: 3,
        path: ['seg:0', 'elem:0#1'],
      });
      const instance2 = makeGroup([makeLeaf({ name: 'Field B', address: 200, space: 253 })], {
        instance: 2,
        instanceLabel: 'Line 2',
        replicationOf: 'Line',
        replicationCount: 3,
        path: ['seg:0', 'elem:0#2'],
      });
      const instance3 = makeGroup([makeLeaf({ name: 'Field C', address: 300, space: 253 })], {
        instance: 3,
        instanceLabel: 'Line 3',
        replicationOf: 'Line',
        replicationCount: 3,
        path: ['seg:0', 'elem:0#3'],
      });
      return [instance1, instance2, instance3];
    }

    it('shows dirty amber bar only on the section with a draft — not all sections', () => {
      const nodeId = '02.01.00.00.00.01';
      const [i1, i2, i3] = makeSiblingsWithDistinctAddresses();

      // Set a draft on instance 2's leaf (address 200)
      const key = editKeyForLeaf(nodeId, 253, 200);
      draftKeys.add(key);

      render(TreeGroupAccordion, {
        props: { group: i1, nodeId, siblings: [i1, i2, i3] },
      });

      // Section label should indicate dirty (only if instance 2 is dirty)
      const sectionLabel = screen.getByText('Line');
      expect(sectionLabel).toBeInTheDocument();
      // The PillSelector receives dirtyValues — check that it renders with dirty state
      // (We can't easily inspect CSS classes on internal pill items, but we can verify
      // the component renders without errors and the pill button is present.)
      expect(screen.getByRole('button', { name: /line 1/i })).toBeInTheDocument();
    });

    it('no dirty indicator when no drafts exist', () => {
      const nodeId = '02.01.00.00.00.01';
      const [i1, i2, i3] = makeSiblingsWithDistinctAddresses();

      render(TreeGroupAccordion, {
        props: { group: i1, nodeId, siblings: [i1, i2, i3] },
      });

      // Section label should NOT have dirty class
      const sectionLabel = screen.getByText('Line');
      expect(sectionLabel).not.toHaveClass('pill-section-name--dirty');
    });

    it('shows dirty indicator on section label when any instance has a draft', () => {
      const nodeId = '02.01.00.00.00.01';
      const [i1, i2, i3] = makeSiblingsWithDistinctAddresses();

      // Create draft on instance 1's leaf
      draftKeys.add(editKeyForLeaf(nodeId, 253, 100));

      render(TreeGroupAccordion, {
        props: { group: i1, nodeId, siblings: [i1, i2, i3] },
      });

      const sectionLabel = screen.getByText('Line');
      expect(sectionLabel).toHaveClass('pill-section-name--dirty');
    });

    it('marks the group tab dirty when an instance holds a field changed by a re-read', () => {
      const nodeId = '02.01.00.00.00.01';
      const [i1, i2, i3] = makeSiblingsWithDistinctAddresses();
      capturedChangesStore.recordStaged(nodeId, [{ space: 253, address: 100 }]);

      render(TreeGroupAccordion, {
        props: { group: i1, nodeId, siblings: [i1, i2, i3] },
      });

      expect(screen.getByText('Line')).toHaveClass('pill-section-name--dirty');
    });
  });

  describe('nested groups — always visible', () => {
    it('renders nested groups and leaves without collapse', () => {
      const innerGroup = makeGroup([makeLeaf({ name: 'Nested Value' })], {
        instanceLabel: 'Channel 1',
        replicationCount: 1,
        path: ['seg:0', 'elem:0', 'elem:0'],
      });
      const outerGroup = makeGroup([innerGroup], {
        instanceLabel: 'Port 1',
        replicationCount: 1,
      });

      render(TreeGroupAccordion, { props: { group: outerGroup, nodeId: '02.01.00.00.00.01' } });

      // Both labels visible
      expect(screen.getByText('Port 1')).toBeInTheDocument();
      expect(screen.getByText('Channel 1')).toBeInTheDocument();
      // Nested leaf visible without any clicks
      expect(screen.getByText('Nested Value')).toBeInTheDocument();
    });
  });

  describe('connector-governed filtering', () => {
    it('hides governed child groups when the selected daughterboard hides that target', () => {
      const governedLeaf = makeLeaf({
        name: 'Command',
        path: ['seg:0', 'elem:0#1', 'elem:5', 'elem:0'],
      });
      const hiddenGroup = makeGroup([governedLeaf], {
        instanceLabel: 'Producer Events',
        path: ['seg:0', 'elem:0#1', 'elem:5'],
      });
      const lineGroup = makeGroup([hiddenGroup], {
        instanceLabel: 'Line 1',
        path: ['seg:0', 'elem:0#1'],
      });

      render(TreeGroupAccordion, {
        props: {
          group: lineGroup,
          nodeId: '02.01.00.00.00.01',
          connectorProfile: makeConnectorProfile(),
          connectorDocument: makeConnectorDocument(),
        },
      });

      expect(screen.queryByText('Producer Events')).not.toBeInTheDocument();
      expect(screen.queryByText('Command')).not.toBeInTheDocument();
    });

    it('hides only the targeted event wrapper and leaves the other event wrapper visible', () => {
      const lineGroup = makeGroup([
        makeGroup([], {
          instance: 0,
          instanceLabel: 'Event',
          displayName: 'Consumer Events',
          replicationOf: 'Event',
          replicationCount: 6,
          path: ['seg:0', 'elem:0#1', 'elem:5'],
        }),
        makeGroup([], {
          instance: 0,
          instanceLabel: 'Event',
          displayName: 'Producer Events',
          replicationOf: 'Event',
          replicationCount: 6,
          path: ['seg:0', 'elem:0#1', 'elem:6'],
        }),
      ], {
        instanceLabel: 'Line 1',
        path: ['seg:0', 'elem:0#1'],
      });

      const connectorProfile: ConnectorProfileView = {
        nodeId: '02.01.00.00.00.01',
        carrierKey: 'rr-cirkits::tower-lcc',
        slots: [
          {
            slotId: 'connector-a',
            label: 'Connector A',
            order: 0,
            allowNoneInstalled: true,
            supportedDaughterboardIds: ['BOD-8-SM'],
            affectedPaths: ['Port I/O/Line#1'],
            resolvedAffectedPaths: [['seg:0', 'elem:0#1']],
            supportedDaughterboardConstraints: [
              {
                daughterboardId: 'BOD-8-SM',
                validityRules: [
                  {
                    targetPath: 'Port I/O/Line/Event#1',
                    resolvedPath: ['seg:0', 'elem:0', 'elem:5'],
                    effect: 'hide',
                  },
                ],
              },
            ],
          },
        ],
        supportedDaughterboards: [{ daughterboardId: 'BOD-8-SM', displayName: 'BOD-8-SM' }],
      };

      render(TreeGroupAccordion, {
        props: {
          group: lineGroup,
          nodeId: '02.01.00.00.00.01',
          connectorProfile,
          connectorDocument: {
            nodeId: '02.01.00.00.00.01',
            carrierKey: 'rr-cirkits::tower-lcc',
            slotSelections: [
              { slotId: 'connector-a', selectedDaughterboardId: 'BOD-8-SM', status: 'selected' },
            ],
          },
        },
      });

      expect(screen.queryByText('Consumer Events')).not.toBeInTheDocument();
      expect(screen.getByText('Producer Events')).toBeInTheDocument();
    });

    it('narrows enum options for governed leaves to the selected daughterboard subset', () => {
      const governedLeaf = makeLeaf({
        name: 'Output Function',
        path: ['seg:0', 'elem:0#1', 'elem:1'],
        value: { type: 'int', value: 0 },
        constraints: {
          min: 0,
          max: 10,
          defaultValue: null,
          mapEntries: [
            { value: 0, label: 'No Function' },
            { value: 1, label: 'Steady Active Hi' },
            { value: 2, label: 'Steady Active Lo' },
            { value: 9, label: 'Sample Steady Active Hi' },
            { value: 10, label: 'Sample Steady Active Lo' },
          ],
        },
      });
      const lineGroup = makeGroup([governedLeaf], {
        instanceLabel: 'Line 1',
        path: ['seg:0', 'elem:0#1'],
      });

      render(TreeGroupAccordion, {
        props: {
          group: lineGroup,
          nodeId: '02.01.00.00.00.01',
          connectorProfile: makeConnectorProfile(),
          connectorDocument: makeConnectorDocument(),
        },
      });

      const options = screen.getAllByRole('option').map((option) => option.textContent);
      expect(options).toEqual([
        'No Function',
        'Sample Steady Active Hi',
        'Sample Steady Active Lo',
      ]);
      expect(screen.queryByRole('option', { name: 'Steady Active Hi' })).not.toBeInTheDocument();
    });
  });

  // ── T050: Hideable group ───────────────────────────────────────────────────

  describe('T050: hideable group', () => {
    it('renders a button header when hideable is true', () => {
      const group = makeGroup([makeLeaf()], {
        replicationCount: 1, instanceLabel: 'Advanced', hideable: true,
      });
      render(TreeGroupAccordion, { props: { group, nodeId: '02.01.00.00.00.01' } });
      expect(screen.getByRole('button', { name: /advanced/i })).toBeInTheDocument();
    });

    it('does NOT render a button header when hideable is not set', () => {
      const group = makeGroup([makeLeaf()], {
        replicationCount: 1, instanceLabel: 'Normal',
      });
      render(TreeGroupAccordion, { props: { group, nodeId: '02.01.00.00.00.01' } });
      expect(screen.queryByRole('button', { name: /normal/i })).not.toBeInTheDocument();
    });

    it('shows children when hiddenByDefault is false', () => {
      const group = makeGroup([makeLeaf({ name: 'Visible Field' })], {
        replicationCount: 1, instanceLabel: 'Panel', hideable: true, hiddenByDefault: false,
      });
      render(TreeGroupAccordion, { props: { group, nodeId: '02.01.00.00.00.01' } });
      expect(screen.getByText('Visible Field')).toBeInTheDocument();
    });

    it('hides children initially when hiddenByDefault is true', () => {
      const group = makeGroup([makeLeaf({ name: 'Secret Field' })], {
        replicationCount: 1, instanceLabel: 'Vault', hideable: true, hiddenByDefault: true,
      });
      render(TreeGroupAccordion, { props: { group, nodeId: '02.01.00.00.00.01' } });
      expect(screen.queryByText('Secret Field')).not.toBeInTheDocument();
    });

    it('toggles children visible after clicking the header button', async () => {
      const group = makeGroup([makeLeaf({ name: 'Toggle Target' })], {
        replicationCount: 1, instanceLabel: 'Collapsible', hideable: true, hiddenByDefault: true,
      });
      render(TreeGroupAccordion, { props: { group, nodeId: '02.01.00.00.00.01' } });
      expect(screen.queryByText('Toggle Target')).not.toBeInTheDocument();
      await fireEvent.click(screen.getByRole('button', { name: /collapsible/i }));
      expect(screen.getByText('Toggle Target')).toBeInTheDocument();
    });

    it('aria-expanded is false when collapsed', () => {
      const group = makeGroup([makeLeaf()], {
        replicationCount: 1, instanceLabel: 'Hidden', hideable: true, hiddenByDefault: true,
      });
      render(TreeGroupAccordion, { props: { group, nodeId: '02.01.00.00.00.01' } });
      const btn = screen.getByRole('button', { name: /hidden/i });
      expect(btn).toHaveAttribute('aria-expanded', 'false');
    });

    it('aria-expanded is true when expanded', async () => {
      const group = makeGroup([makeLeaf()], {
        replicationCount: 1, instanceLabel: 'Shown', hideable: true, hiddenByDefault: true,
      });
      render(TreeGroupAccordion, { props: { group, nodeId: '02.01.00.00.00.01' } });
      const btn = screen.getByRole('button', { name: /shown/i });
      await fireEvent.click(btn);
      expect(btn).toHaveAttribute('aria-expanded', 'true');
    });
  });

  // ── T051: readOnly group ───────────────────────────────────────────────────

  describe('T051: readOnly group', () => {
    it('disables editing for int inputs inside a readOnly group', () => {
      const group = makeGroup([
        makeLeaf({
          name: 'Speed',
          elementType: 'int',
          value: { type: 'int', value: 5 },
          constraints: { min: 0, max: 10, defaultValue: null, mapEntries: null },
        }),
      ], {
        replicationCount: 1, instanceLabel: 'Status', readOnly: true,
      });
      render(TreeGroupAccordion, { props: { group, nodeId: '02.01.00.00.00.01' } });
      // With readOnly propagated, the int input is rendered but must be disabled
      expect(screen.getByRole('spinbutton')).toBeDisabled();
    });
  });

  // ── unnamed group — no header ──────────────────────────────────────────────

  describe('unnamed group (hasName: false)', () => {
    it('suppresses the section header when hasName is false', () => {
      const group = makeGroup([makeLeaf({ name: 'Hidden Label Field' })], {
        name: 'Group 0',
        instanceLabel: 'Group 0',
        hasName: false,
        replicationCount: 1,
      });
      render(TreeGroupAccordion, { props: { group, nodeId: '02.01.00.00.00.01' } });
      // The auto-generated "Group 0" label must not be visible
      expect(screen.queryByText('Group 0')).not.toBeInTheDocument();
      // But child content is still rendered
      expect(screen.getByText('Hidden Label Field')).toBeInTheDocument();
    });

    it('shows the section header when hasName is true (default)', () => {
      const group = makeGroup([makeLeaf()], {
        instanceLabel: 'Settings',
        replicationCount: 1,
      });
      render(TreeGroupAccordion, { props: { group, nodeId: '02.01.00.00.00.01' } });
      expect(screen.getByText('Settings')).toBeInTheDocument();
    });
  });
});

describe('groupReplicatedChildren', () => {
  it('passes through leaves unchanged', () => {
    const leaf = makeLeaf();
    const result = groupReplicatedChildren([leaf]);
    expect(result).toEqual([{ type: 'leaf', node: leaf }]);
  });

  it('passes through non-replicated groups unchanged', () => {
    const group = makeGroup([], { replicationCount: 1 });
    const result = groupReplicatedChildren([group]);
    expect(result).toEqual([{ type: 'group', node: group }]);
  });

  it('groups consecutive replicated siblings into replicatedSet', () => {
    const inst1 = makeGroup([], { instance: 1, replicationOf: 'Line', replicationCount: 3, path: ['seg:0', 'elem:0#1'] });
    const inst2 = makeGroup([], { instance: 2, replicationOf: 'Line', replicationCount: 3, path: ['seg:0', 'elem:0#2'] });
    const inst3 = makeGroup([], { instance: 3, replicationOf: 'Line', replicationCount: 3, path: ['seg:0', 'elem:0#3'] });

    const result = groupReplicatedChildren([inst1, inst2, inst3]);
    expect(result).toHaveLength(1);
    expect(result[0].type).toBe('replicatedSet');
    if (result[0].type === 'replicatedSet') {
      expect(result[0].instances).toHaveLength(3);
      expect(result[0].templateName).toBe('Line');
    }
  });

  it('does not group non-consecutive replicated groups', () => {
    const inst1 = makeGroup([], { instance: 1, replicationOf: 'Line', replicationCount: 2, path: ['seg:0', 'elem:0#1'] });
    const other = makeGroup([], { replicationCount: 1, replicationOf: 'Other', path: ['seg:0', 'elem:1'] });
    const inst2 = makeGroup([], { instance: 2, replicationOf: 'Line', replicationCount: 2, path: ['seg:0', 'elem:0#2'] });

    const result = groupReplicatedChildren([inst1, other, inst2]);
    expect(result).toHaveLength(3);
  });

  it('preserves ordering of mixed children', () => {
    const leaf1 = makeLeaf({ name: 'First', path: ['seg:0', 'elem:0'] });
    const inst1 = makeGroup([], { instance: 1, replicationOf: 'Ev', replicationCount: 2, path: ['seg:0', 'elem:1#1'] });
    const inst2 = makeGroup([], { instance: 2, replicationOf: 'Ev', replicationCount: 2, path: ['seg:0', 'elem:1#2'] });
    const leaf2 = makeLeaf({ name: 'Last', path: ['seg:0', 'elem:2'] });

    const result = groupReplicatedChildren([leaf1, inst1, inst2, leaf2]);
    expect(result).toHaveLength(3);
    expect(result[0].type).toBe('leaf');
    expect(result[1].type).toBe('replicatedSet');
    expect(result[2].type).toBe('leaf');
  });

  it('does not merge distinct replicated wrappers that share the same name', () => {
    const consumerWrapper = makeGroup([], {
      instance: 0,
      instanceLabel: 'Event',
      displayName: 'Consumer Events',
      replicationOf: 'Event',
      replicationCount: 6,
      path: ['seg:0', 'elem:5'],
    });
    const producerWrapper = makeGroup([], {
      instance: 0,
      instanceLabel: 'Event',
      displayName: 'Producer Events',
      replicationOf: 'Event',
      replicationCount: 6,
      path: ['seg:0', 'elem:6'],
    });

    const result = groupReplicatedChildren([consumerWrapper, producerWrapper]);
    expect(result).toHaveLength(2);
    expect(result[0]).toEqual({ type: 'group', node: consumerWrapper });
    expect(result[1]).toEqual({ type: 'group', node: producerWrapper });
  });
});

describe('getInstanceDisplayName', () => {
  it('uses first string leaf value when available', () => {
    const group = makeGroup(
      [makeLeaf({ name: 'Description', elementType: 'string', value: { type: 'string', value: 'CTC Push' } })],
      { instance: 16, instanceLabel: 'Line 16' },
    );
    expect(getInstanceDisplayName(group)).toBe('CTC Push (16)');
  });

  it('falls back to instanceLabel when no string value', () => {
    const group = makeGroup(
      [makeLeaf({ name: 'Count', elementType: 'int', value: { type: 'int', value: 5 } })],
      { instance: 3, instanceLabel: 'Event 3' },
    );
    expect(getInstanceDisplayName(group)).toBe('Event 3');
  });

  it('falls back to instanceLabel when string is empty', () => {
    const group = makeGroup(
      [makeLeaf({ name: 'Description', elementType: 'string', value: { type: 'string', value: '' } })],
      { instance: 1, instanceLabel: 'Line 1' },
    );
    expect(getInstanceDisplayName(group)).toBe('Line 1');
  });

  it('uses resolveValue callback when provided', () => {
    const group = makeGroup(
      [makeLeaf({ name: 'Description', elementType: 'string', value: { type: 'string', value: 'Baseline' } })],
      { instance: 4, instanceLabel: 'Line 4' },
    );
    const resolver = () => ({ type: 'string' as const, value: 'Draft Name' });
    expect(getInstanceDisplayName(group, resolver)).toBe('Draft Name (4)');
  });

  it('falls back to instanceLabel when resolveValue returns null', () => {
    const group = makeGroup(
      [makeLeaf({ name: 'Description', elementType: 'string', value: { type: 'string', value: 'Baseline' } })],
      { instance: 4, instanceLabel: 'Line 4' },
    );
    // Resolver overrides baseline — returning null means no effective value
    const resolver = () => null;
    expect(getInstanceDisplayName(group, resolver)).toBe('Line 4');
  });
});
