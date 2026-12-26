/**
 * The one owner of the display names of signal types and their lamps, and of what
 * the modeler is told about a type. Which lamps a signal has comes from the
 * preview's lamp sets.
 */
import type { SignalLamp, SignalType } from '$lib/api/signaling';
import { joinNames } from './joinNames';

/**
 * How one signal type names its lamps: a word per aspect and the noun a lamp of the type is. A color
 * lamp is named by its word alone ("Red"); a row or pair keeps its noun in the name ("Red pair").
 */
interface LampNaming {
  words: Record<SignalLamp, string>;
  noun: 'lamp' | 'row' | 'pair';
}

const COLOR_WORDS = { stop: 'Red', approach: 'Yellow', clear: 'Green' };
const COLOR_LAMPS: LampNaming = { words: COLOR_WORDS, noun: 'lamp' };

const LAMP_NAMING: Record<SignalType, LampNaming> = {
  searchlightTwoLed: COLOR_LAMPS,
  searchlightThreeLed: COLOR_LAMPS,
  colorLight: COLOR_LAMPS,
  positionLight: { words: { stop: 'Horizontal', approach: 'Diagonal', clear: 'Vertical' }, noun: 'row' },
  colorPositionLight: { words: COLOR_WORDS, noun: 'pair' },
};

const sentenceStart = (text: string): string => text.charAt(0).toUpperCase() + text.slice(1);

/** A lamp's display name, for titles and labels: "Red", "Horizontal row", "Red pair". */
export function lampName(type: SignalType, lamp: SignalLamp): string {
  const { words, noun } = LAMP_NAMING[type];
  return noun === 'lamp' ? words[lamp] : `${words[lamp]} ${noun}`;
}

/** Lamps as named inside a sentence, sharing the noun: "red lamp", "horizontal, diagonal and vertical rows". */
export function lampsPhrase(type: SignalType, lamps: readonly SignalLamp[]): string {
  const { words, noun } = LAMP_NAMING[type];
  return `${joinNames(lamps.map((lamp) => words[lamp].toLowerCase()))} ${noun}${lamps.length > 1 ? 's' : ''}`;
}

/** One lamp as a field or control label, saying what it is: "Red lamp", "Horizontal row". */
export function lampRoleName(type: SignalType, lamp: SignalLamp): string {
  return sentenceStart(lampsPhrase(type, [lamp]));
}

/** Several lamps by their display names, inside a sentence: "red and green". */
export function lampNamesText(type: SignalType, lamps: readonly SignalLamp[]): string {
  return joinNames(lamps.map((lamp) => lampName(type, lamp).toLowerCase()));
}

/** The same list where it stands alone: "Red and green". */
export function lampNamesLabel(type: SignalType, lamps: readonly SignalLamp[]): string {
  return sentenceStart(lampNamesText(type, lamps));
}

const SIGNAL_TYPE_NAMES: Record<SignalType, string> = {
  searchlightTwoLed: 'Searchlight, two LEDs',
  searchlightThreeLed: 'Searchlight, three LEDs',
  colorLight: 'Color light',
  positionLight: 'Position light',
  colorPositionLight: 'Color position light',
};

export const signalTypeName = (type: SignalType): string => SIGNAL_TYPE_NAMES[type];

/** What the modeler is told about a position light's center lamp. */
export const CENTER_LAMP_NOTE = 'The center lamp is wired to stay lit and does not use a pin.';
