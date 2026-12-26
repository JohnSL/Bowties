/**
 * The one owner of the display names of signal types and their lamps. Which
 * lamps a signal has comes from the preview's lamp sets.
 */
import type { SignalLamp, SignalType } from '$lib/api/signaling';

const LAMP_NAMES: Record<SignalLamp, string> = { stop: 'Red', approach: 'Yellow', clear: 'Green' };

export const lampName = (lamp: SignalLamp): string => LAMP_NAMES[lamp];

const SIGNAL_TYPE_NAMES: Record<SignalType, string> = {
  searchlightTwoLed: 'Searchlight, two LEDs',
  searchlightThreeLed: 'Searchlight, three LEDs',
  colorLight: 'Color light',
  positionLight: 'Position light',
  colorPositionLight: 'Color position light',
};

export const signalTypeName = (type: SignalType): string => SIGNAL_TYPE_NAMES[type];
