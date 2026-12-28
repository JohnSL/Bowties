import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/svelte';
import SignalHeadShapes from './SignalHeadShapes.svelte';
import type { SignalType } from '$lib/api/signaling';

const OFF = '#39414a';

const TYPES: SignalType[] = [
  'searchlightTwoLed', 'searchlightThreeLed', 'colorLight', 'positionLight', 'colorPositionLight',
];

describe('SignalHeadShapes', () => {
  it.each(TYPES)('draws a %s head with no lamp lit when there is no appearance', (signalType) => {
    const { container } = render(SignalHeadShapes, { props: { signalType, lit: null } });
    const lamps = [...container.querySelectorAll('circle[data-lamp]')];
    expect(lamps.length).toBeGreaterThan(0);
    expect(lamps.filter((c) => c.getAttribute('fill') !== OFF)).toEqual([]);
    expect(container.querySelector('g')).not.toBeNull();
    expect(container.querySelector('svg')).toBeNull();
  });
});
