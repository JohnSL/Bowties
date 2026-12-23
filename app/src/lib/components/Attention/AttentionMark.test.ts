import { describe, it, expect } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import AttentionMark from './AttentionMark.svelte';
import AttentionMarkSvg from './AttentionMarkSvg.svelte';

describe('AttentionMark', () => {
  it('is a decorative circled "!" with no spoken text by default', () => {
    render(AttentionMark);
    const mark = screen.getByTestId('attention-mark');
    expect(mark).toHaveTextContent('!');
    expect(mark).toHaveAttribute('aria-hidden', 'true');
    expect(mark.nextElementSibling).toBeNull();
  });

  it('adds visually-hidden words when given a label', () => {
    const { container } = render(AttentionMark, { props: { label: ', needs attention' } });
    expect(container).toHaveTextContent(', needs attention');
    expect(screen.getByTestId('attention-mark')).toHaveAttribute('aria-hidden', 'true');
  });

  it('takes its size from the prop', () => {
    render(AttentionMark, { props: { size: 20 } });
    expect(screen.getByTestId('attention-mark')).toHaveStyle({ width: '20px', height: '20px' });
  });
});

describe('AttentionMarkSvg', () => {
  it('draws the same circled "!" and names itself when given a title', () => {
    const { container } = render(AttentionMarkSvg, { props: { cx: 10, cy: 10, title: 'Cedar East has a warning' } });
    expect(container.querySelector('circle')).not.toBeNull();
    expect(container.querySelector('title')?.textContent).toBe('Cedar East has a warning');
    expect(container.textContent).toContain('!');
  });
});
