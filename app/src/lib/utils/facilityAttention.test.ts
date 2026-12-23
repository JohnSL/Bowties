import { describe, it, expect } from 'vitest';
import { attentionSummaryText, withAttentionStatus } from './facilityAttention';

describe('attentionSummaryText', () => {
  it('counts what needs attention and points to Edit', () => {
    expect(attentionSummaryText(1)).toBe('1 needs attention · Open Edit to review');
    expect(attentionSummaryText(3)).toBe('3 need attention · Open Edit to review');
  });
});

describe('withAttentionStatus', () => {
  it('turns a wired chip into "Wired · N to fix" when warnings exist', () => {
    expect(withAttentionStatus({ text: 'Wired', tone: 'wired' }, 2)).toEqual({ text: 'Wired · 2 to fix', tone: 'incomplete' });
  });
  it('leaves a wired chip alone without warnings', () => {
    expect(withAttentionStatus({ text: 'Wired', tone: 'wired' }, 0)).toEqual({ text: 'Wired', tone: 'wired' });
  });
  it('leaves Incomplete and other chips as they are', () => {
    const chip = { text: 'Incomplete', tone: 'incomplete' as const };
    expect(withAttentionStatus(chip, 4)).toEqual(chip);
  });
});
