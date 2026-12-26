import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/svelte';
import BlockSignalsEditor from './BlockSignalsEditor.svelte';
import AppearanceStep from './AppearanceStep.svelte';
import { LAMP_SETS, fakeView, spyActions } from './editorTestSupport';

describe('AppearanceStep', () => {
  const typeRadio = (name: RegExp) => within(screen.getByRole('region', { name: 'Signal type' })).getByRole('radio', { name });
  const appearanceRows = () => within(within(screen.getByRole('region', { name: 'Appearance for each indication' })).getByRole('table'))
    .getAllByRole('row').slice(1).map((row) => row.textContent);

  it('offers all five types in order, with two-LED searchlight selected for a new facility', async () => {
    const actions = spyActions();
    render(AppearanceStep, { props: { view: fakeView({ step: 'appearance' }), actions } });

    const radios = within(screen.getByRole('group', { name: 'Signal type' })).getAllByRole('radio');
    expect(radios.map((radio) => radio.closest('label')!.querySelector('.radio-title')!.textContent)).toEqual([
      'Searchlight, two LEDs', 'Searchlight, three LEDs', 'Color light', 'Position light', 'Color position light',
    ]);
    for (const radio of radios) expect(radio).toBeEnabled();
    expect(typeRadio(/Searchlight, two LEDs/)).toBeChecked();
    for (const description of [
      'Red and green LEDs. Approach lights both together.',
      'Red, yellow and green LEDs, one lit at a time.',
      'Separate red, yellow, and green lamps.',
      'Rows of lamps; the angle of the row is the aspect.',
      'Pairs of colored lamps; color and angle both carry the aspect.',
    ]) expect(screen.getByText(description)).toBeInTheDocument();

    await fireEvent.click(typeRadio(/^Position light/));
    expect(actions.setSignalType).toHaveBeenCalledWith('positionLight');
  });

  it.each([
    ['searchlightTwoLed', 'searchlight', ['StopRed', 'ApproachRed and green', 'ClearGreen'], 'Searchlight, two LEDs: yellow lens (red and green together)'],
    ['colorLight', 'color light', ['StopRed', 'ApproachYellow', 'ClearGreen'], 'Color light: yellow lamp lit'],
    ['positionLight', 'position light', ['StopHorizontal row', 'ApproachDiagonal row', 'ClearVertical row'], 'Position light: diagonal row and center lit'],
    ['colorPositionLight', 'color position light', ['StopRed pair', 'ApproachYellow pair', 'ClearGreen pair'], 'Color position light: yellow pair lit'],
  ] as const)('previews and names each indication of a %s', (signalType, head, rows, approachDrawing) => {
    const view = fakeView({
      step: 'appearance',
      settings: { ...fakeView().settings, signalType },
      lampSet: LAMP_SETS[signalType],
    });
    render(AppearanceStep, { props: { view, actions: spyActions() } });

    expect(appearanceRows()).toEqual(rows);
    const table = within(screen.getByRole('table'));
    expect(table.getAllByRole('img')).toHaveLength(3);
    expect(table.getByRole('img', { name: approachDrawing })).toBeInTheDocument();
    expect(screen.getByText(`One ${head} head, always lit.`)).toBeInTheDocument();
    const note = screen.queryByText('The center lamp is wired to stay lit and does not use a pin.');
    if (signalType === 'positionLight') expect(note).toBeInTheDocument();
    else expect(note).not.toBeInTheDocument();
  });

  it('shows an existing facility\'s type as fixed and says why', () => {
    const view = fakeView({
      step: 'appearance',
      mode: 'edit',
      canChangeSignalType: false,
      settings: { ...fakeView().settings, signalType: 'searchlightThreeLed' },
      lampSet: LAMP_SETS.searchlightThreeLed,
    });
    render(AppearanceStep, { props: { view, actions: spyActions() } });

    expect(typeRadio(/Searchlight, three LEDs/)).toBeChecked();
    for (const name of [/two LEDs/, /three LEDs/, /Color light/, /^Position light/, /Color position light/]) expect(typeRadio(name)).toBeDisabled();
    expect(screen.getByText('The signal type is chosen when a facility is created and can\'t be changed.')).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/later release/i);
  });

  it('keeps the other settings fixed, with no "later" text and no reason while the type can be chosen', () => {
    render(AppearanceStep, { props: { view: fakeView({ step: 'appearance' }), actions: spyActions() } });

    const settings = screen.getByRole('region', { name: 'Signal type' });
    expect(within(settings).getByRole('radio', { name: 'Always lit' })).toBeChecked();
    expect(within(settings).getByRole('radio', { name: 'Lit when a train approaches' })).toBeDisabled();
    expect(within(settings).getByRole('checkbox', { name: /Override for this signal/ })).toBeDisabled();
    expect(screen.queryByText(/can't be changed/)).not.toBeInTheDocument();
    expect(screen.queryByText(/try the signals/i)).not.toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/later release/i);
  });

  it('tabulates the lamps the chosen type lights for each indication of the selected signal', () => {
    const { unmount } = render(AppearanceStep, { props: { view: fakeView({ step: 'appearance' }), actions: spyActions() } });
    const panel = screen.getByRole('region', { name: 'Appearance for each indication' });
    expect(within(panel).getByRole('heading', { name: /Cedar Hill East/ })).toBeInTheDocument();
    expect(appearanceRows()).toEqual(['StopRed', 'ApproachRed and green', 'ClearGreen']);
    unmount();

    render(AppearanceStep, { props: { view: fakeView({ step: 'appearance', lampSet: LAMP_SETS.searchlightThreeLed }), actions: spyActions() } });
    expect(appearanceRows()).toEqual(['StopRed', 'ApproachYellow', 'ClearGreen']);
  });

  it('shows no table until the preview has given the lamps', () => {
    render(AppearanceStep, { props: { view: fakeView({ step: 'appearance', preview: null, lampSet: null, lamps: [] }), actions: spyActions() } });
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });

  it('is reached with Next: Appearance and leaves with Back or Next: Wiring', async () => {
    const actions = spyActions();
    render(BlockSignalsEditor, { props: { view: fakeView({ step: 'appearance' }), actions, detectedBlocks: [] } });
    expect(screen.getByRole('region', { name: 'Appearance for each indication' })).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect(actions.navigate).toHaveBeenCalledWith('aspects');
    await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
    expect(actions.navigate).toHaveBeenCalledWith('wiring');
  });
});
