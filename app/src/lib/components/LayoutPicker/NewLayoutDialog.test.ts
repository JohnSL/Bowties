import { describe, it, expect, vi } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import NewLayoutDialog from './NewLayoutDialog.svelte';

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));

describe('NewLayoutDialog wording', () => {
  const callbacks = { onCancel: vi.fn(), onCreate: vi.fn() };

  it('reads as New Layout / Create Layout by default', () => {
    render(NewLayoutDialog, { props: { visible: true, ...callbacks } });

    expect(screen.getByText('New Layout')).toBeInTheDocument();
    expect(screen.getByTestId('new-layout-create')).toHaveTextContent('Create Layout');
  });

  it('takes the title and confirm label of the caller', () => {
    render(NewLayoutDialog, {
      props: { visible: true, title: 'Save Layout As', confirmLabel: 'Save As', ...callbacks },
    });

    expect(screen.getByRole('dialog', { name: 'Save Layout As' })).toBeInTheDocument();
    expect(screen.getByTestId('new-layout-create')).toHaveTextContent('Save As');
    expect(screen.queryByText('New Layout')).not.toBeInTheDocument();
  });
});
