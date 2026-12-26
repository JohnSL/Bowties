import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/svelte';
import BlockSignalsEditor from './BlockSignalsEditor.svelte';
import AppearanceStep from './AppearanceStep.svelte';
import { LAMP_SETS, fakeView, spyActions } from './editorTestSupport';

describe('AppearanceStep', () => {
  const typeRadio = (name: RegExp) => within(screen.getByRole('region', { name: 'Signal type' })).getByRole('radio', { name });
  const appearanceRows = () => within(within(screen.getByRole('region', { name: 'Appearance for each indication' })).getByRole('table'))
    .getAllByRole('row').slice(1).map((row) => row.textContent);

  it('offers a searchlight with two or three LEDs, with two selected for a new facility', async () => {
    const actions = spyActions();
    render(AppearanceStep, { props: { view: fakeView({ step: 'appearance' }), actions } });

    expect(typeRadio(/Searchlight, two LEDs/)).toBeChecked();
    expect(typeRadio(/Searchlight, two LEDs/)).toBeEnabled();
    expect(typeRadio(/Searchlight, three LEDs/)).toBeEnabled();
    expect(typeRadio(/Searchlight, three LEDs/)).not.toBeChecked();
    expect(screen.getByText('Red and green LEDs. Approach lights both together.')).toBeInTheDocument();
    expect(screen.getByText('Red, yellow and green LEDs, one lit at a time.')).toBeInTheDocument();
    expect(typeRadio(/Color light/)).toBeDisabled();
    expect(typeRadio(/Position light/)).toBeDisabled();

    await fireEvent.click(typeRadio(/Searchlight, three LEDs/));
    expect(actions.setSignalType).toHaveBeenCalledWith('searchlightThreeLed');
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
    for (const name of [/two LEDs/, /three LEDs/, /Color light/, /Position light/]) expect(typeRadio(name)).toBeDisabled();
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
