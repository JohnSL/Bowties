import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import SignalHeadPreview from './SignalHeadPreview.svelte';
import type { SignalLamp, SignalType } from '$lib/api/signaling';

const OFF = '#39414a';
const RED = '#ef5350';
const YELLOW = '#ffcf44';
const GREEN = '#54c985';
const AMBER = '#ffdc7e';

/** The lit lamps of the drawing as `cx,cy fill`. */
const litCircles = (svg: Element) => [...svg.querySelectorAll('circle[data-lamp]')]
  .filter((c) => c.getAttribute('fill') !== OFF)
  .map((c) => `${c.getAttribute('cx')},${c.getAttribute('cy')} ${c.getAttribute('fill')}`);

describe('SignalHeadPreview', () => {
  const cases: Array<[SignalType, SignalLamp[], string, string[]]> = [
    ['searchlightTwoLed', ['stop', 'clear'], 'Searchlight, two LEDs: yellow lens (red and green together)', [`29,29 ${YELLOW}`]],
    ['searchlightTwoLed', ['stop'], 'Searchlight, two LEDs: red lens', [`29,29 ${RED}`]],
    ['searchlightThreeLed', ['approach'], 'Searchlight, three LEDs: yellow lens', [`29,29 ${YELLOW}`]],
    ['colorLight', ['stop'], 'Color light: red lamp lit', [`17,17 ${RED}`]],
    ['colorLight', ['clear'], 'Color light: green lamp lit', [`17,51 ${GREEN}`]],
    ['positionLight', ['stop'], 'Position light: horizontal row and center lit', [`14,29 ${AMBER}`, `44,29 ${AMBER}`, `29,29 ${AMBER}`]],
    ['positionLight', ['approach'], 'Position light: diagonal row and center lit', [`18.4,39.6 ${AMBER}`, `39.6,18.4 ${AMBER}`, `29,29 ${AMBER}`]],
    ['positionLight', ['clear'], 'Position light: vertical row and center lit', [`29,14 ${AMBER}`, `29,44 ${AMBER}`, `29,29 ${AMBER}`]],
    ['colorPositionLight', ['stop'], 'Color position light: red pair lit', [`14,29 ${RED}`, `44,29 ${RED}`]],
    ['colorPositionLight', ['clear'], 'Color position light: green pair lit', [`29,14 ${GREEN}`, `29,44 ${GREEN}`]],
  ];

  it.each(cases)('draws a %s head with %s lit and says what is lit', (signalType, lit, label, circles) => {
    render(SignalHeadPreview, { props: { signalType, lit } });
    expect(litCircles(screen.getByRole('img', { name: label }))).toEqual(circles);
  });
});
