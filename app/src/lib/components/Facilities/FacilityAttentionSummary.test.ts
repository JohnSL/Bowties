import { describe, it, expect } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import FacilityAttentionSummary from './FacilityAttentionSummary.svelte';

describe('FacilityAttentionSummary', () => {
  it('shows the count line with the attention mark', () => {
    render(FacilityAttentionSummary, { props: { count: 2 } });
    expect(screen.getByTestId('attention-summary')).toHaveTextContent('2 need attention · Open Edit to review');
    expect(screen.getByTestId('attention-mark')).toBeInTheDocument();
  });
  it('draws nothing when nothing needs attention', () => {
    render(FacilityAttentionSummary, { props: { count: 0 } });
    expect(screen.queryByTestId('attention-summary')).toBeNull();
  });
});
