import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';

const { focusConfigFieldMock } = vi.hoisted(() => ({ focusConfigFieldMock: vi.fn() }));
vi.mock('$lib/stores/configFocus.svelte', () => ({
  configFocusStore: { focusConfigField: focusConfigFieldMock },
}));

import ElementLink from './ElementLink.svelte';

describe('ElementLink', () => {
  beforeEach(() => focusConfigFieldMock.mockClear());

  it('renders the label as a link-styled button and focuses the field on click', async () => {
    render(ElementLink, { nodeKey: '020157000001', elementPath: ['seg:0', 'elem:3'], label: 'Port I/O.Delay' });
    const link = screen.getByRole('button', { name: 'Go to Port I/O.Delay in configuration' });
    expect(link).toHaveTextContent('Port I/O.Delay');
    expect(link).toHaveAttribute('title', 'Go to this field in the configuration');
    await fireEvent.click(link);
    expect(focusConfigFieldMock).toHaveBeenCalledWith('020157000001', ['seg:0', 'elem:3']);
  });
});
