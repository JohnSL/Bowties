/**
 * Pure layout for the Automatic Block Signals track drawing, shared by the
 * Blocks page (blocks, turnouts and boundaries) and the Aspects page (a
 * selectable signal per signal block).
 *
 * Every x is computed in list order, left to right. When the list runs
 * westward the drawing is mirrored, so the first block is on the right; use
 * {@link mirrorX} / {@link mirrorRect} / {@link mirrorAnchor} when rendering.
 */
import type {
  ListedBlock,
  Movements,
  SignalPreview,
  SignalType,
  TravelDirection,
} from '$lib/api/signaling';

/** Drawing-only turnout shape, relative to the list (it turns with the list). */
export interface TurnoutShape {
  /** Which end of the turnout the points are at, relative to the list's left-to-right order. */
  face: 'west' | 'east';
  side: 'above' | 'below';
}

export const DEFAULT_TURNOUT_SHAPE: TurnoutShape = { face: 'west', side: 'below' };

export type TrackSelection =
  | { kind: 'block'; blockId: string }
  | { kind: 'turnout'; turnoutId: string }
  | null;

export interface TrackInput {
  mode: 'blocks' | 'signals' | 'summary';
  blocks: ListedBlock[];
  direction: TravelDirection;
  movements: Movements;
  signals: SignalPreview[];
  shapes: Record<string, TurnoutShape>;
  /** Blocks mode: the selected list row. Summary mode draws no selection. */
  selection?: TrackSelection;
  /** Signals mode: the selected signal. */
  selectedSignalId?: string | null;
  /** Signals mode: number of items to resolve per signal. */
  issueCounts?: Record<string, number>;
  /** Signals mode: signals with a facility warning (a mismatch with the board), apart from the blocking count. */
  warnedSignalIds?: readonly string[];
  /** Text shown at each end, or null for nothing (Blocks shows "+ Plant"). */
  endLabels: { start: string | null; end: string | null };
}

/** Where a signal mark stands; all a ghost has, since it has no signal or name. */
export interface SignalPosition {
  /** Joint x the signal stands at. */
  jx: number;
  /** +1 when the signal faces list order, -1 against it. */
  k: 1 | -1;
  /** +1 below the track (eastward signals), -1 above (westward). */
  sy: 1 | -1;
}

export interface DrawnSignal extends SignalPosition {
  signalId: string;
  name: string;
}

export interface DrawnTurnout {
  turnoutId: string;
  name: string;
  blockName: string;
  x: number;
  /** +1 when the leg leaves towards list order, -1 against it. */
  dir: 1 | -1;
  sy: 1 | -1;
  selected: boolean;
  /** For a siding pair, the partner's x; drawn once, from the west-facing turnout. */
  sidingToX: number | null;
  paired: boolean;
}

export interface TrackModel {
  width: number;
  height: number;
  railY: number;
  flip: boolean;
  gap: number;
  joints: number[];
  shade: { x0: number; x1: number } | null;
  blocks: Array<{ blockId: string; name: string; cx: number }>;
  turnouts: DrawnTurnout[];
  signals: Array<DrawnSignal & { selected: boolean; issueCount: number; warned: boolean; protects: string }>;
  ghosts: Array<{ blockId: string; between: string; signals: SignalPosition[] }>;
  ends: Array<{ end: 'start' | 'end'; cx: number; label: string | null }>;
  arrows: { west: boolean; east: boolean };
  /** Room under signal names for a "to resolve" line on the Aspects page. */
  extra: number;
}

export interface Rect { x: number; y: number; width: number; height: number }

/** Where a summary signal drawn as its type of head stands, in drawing coordinates. */
export interface TypedSignalLayout {
  mast: { x0: number; armX: number; y: number };
  /** `rotate` turns the head's top toward the head end of the mast. */
  head: { cx: number; cy: number; rotate: 90 | -90; scale: number };
  name: { x: number; y: number };
  label: { x: number; y: number };
  warning: { cx: number; cy: number };
  /** The room each part takes. */
  boxes: Record<'mast' | 'head' | 'name' | 'label' | 'warning', Rect>;
}

/** A signal head's own width and height, the coordinates `SignalHeadShapes.svelte` draws in. */
export const SIGNAL_HEAD_SIZE: Record<SignalType, readonly [width: number, height: number]> = {
  searchlightTwoLed: [58, 58],
  searchlightThreeLed: [58, 58],
  colorLight: [34, 68],
  positionLight: [58, 58],
  colorPositionLight: [58, 58],
};

const PAD = 104;
const HEAD_SCALE = 0.6;
/** Rail to a typed head's centre: the largest head stays clear of turnout legs and sidings. */
const HEAD_OFFSET = 44;
/** A typed head's post, from its base to the bottom of the head. */
const POST_LENGTH = 20;
/** Estimated width of a character, and height of a line, of 10px text. */
const CHAR = 5.6;
const LINE = 10;
/** The longest of the labels beside a signal: "Approach", "Unknown". */
const LABEL_CHARS = 8;
const GAP = 5;

function opposite(direction: TravelDirection): TravelDirection {
  return direction === 'eastward' ? 'westward' : 'eastward';
}

/** Signal blocks as lists of block indexes, in list order. */
export function signalBlocks(blocks: ListedBlock[]): number[][] {
  const groups: number[][] = [];
  blocks.forEach((block, index) => {
    if (index > 0 && block.joinedToPrevious) groups[groups.length - 1].push(index);
    else groups.push([index]);
  });
  return groups;
}

export function buildTrackModel(
  input: TrackInput,
  /** `typedHeads`: a summary draws each signal as its type of head, which needs more room. */
  { typedHeads = false }: { typedHeads?: boolean } = {},
): TrackModel {
  const { blocks, direction, mode } = input;
  const blocksMode = mode === 'blocks';
  const summaryMode = mode === 'summary';
  const both = input.movements === 'bothDirections';
  const flip = direction === 'westward';
  const geo = {
    east: direction === 'eastward' || both,
    west: direction === 'westward' || both,
  };
  const extra = blocksMode || summaryMode ? 0 : 12;
  const typed = summaryMode && typedHeads;
  const railY = geo.west ? (typed ? 108 : 72 + extra) : 42;
  // a signal box with a "N to resolve" line is 10px taller than the 40px box
  const issueRoom = mode === 'signals' && Object.values(input.issueCounts ?? {}).some((n) => n > 0) ? 6 : 0;
  const height = geo.east ? railY + (typed ? 90 : 52 + extra + issueRoom) : railY + 28;

  // block widths grow with their turnouts; turnouts are spaced evenly, clear of the centre
  const joints: number[] = [];
  const turnoutX = new Map<string, number>();
  let x = PAD;
  blocks.forEach((block, index) => {
    joints[index] = x;
    const n = block.turnouts.length;
    const width = Math.max(180, 90 + 100 * n);
    const slots = Array.from({ length: n + 1 }, (_, k) => x + ((k + 1) * width) / (n + 2));
    slots.splice(Math.floor((n + 1) / 2), 1);
    block.turnouts.forEach((turnout, k) => turnoutX.set(turnout.turnoutId, slots[k]));
    x += width;
  });
  joints[blocks.length] = x;
  const width = x + PAD;

  const groups = signalBlocks(blocks);
  const selection = blocksMode ? input.selection ?? null : null;
  const selectedTurnoutId = selection?.kind === 'turnout' ? selection.turnoutId : null;
  const selectedBlockIndex = selection?.kind === 'block'
    ? blocks.findIndex((block) => block.blockId === selection.blockId)
    : selectedTurnoutId
      ? blocks.findIndex((block) => block.turnouts.some((t) => t.turnoutId === selectedTurnoutId))
      : -1;
  let shade: TrackModel['shade'] = null;
  if (selectedBlockIndex >= 0) {
    const group = groups.find((g) => g.includes(selectedBlockIndex))!;
    shade = { x0: joints[group[0]] + GAP, x1: joints[group[group.length - 1] + 1] - GAP };
  }

  // turnouts, with siding pairs joined
  const ordered = blocks.flatMap((block) =>
    block.turnouts.map((turnout) => ({ turnout, block, shape: input.shapes[turnout.turnoutId] ?? DEFAULT_TURNOUT_SHAPE })),
  );
  const partner = new Map<string, string>();
  for (let k = 0; k < ordered.length - 1; k++) {
    const t = ordered[k], u = ordered[k + 1];
    if (
      t.shape.face === 'west' && u.shape.face === 'east' && t.shape.side === u.shape.side
      && turnoutX.get(u.turnout.turnoutId)! - turnoutX.get(t.turnout.turnoutId)! >= 70
      && !partner.has(t.turnout.turnoutId)
    ) {
      partner.set(t.turnout.turnoutId, u.turnout.turnoutId);
      partner.set(u.turnout.turnoutId, t.turnout.turnoutId);
    }
  }
  const turnouts: DrawnTurnout[] = ordered.map(({ turnout, block, shape }) => {
    const mate = partner.get(turnout.turnoutId);
    return {
      turnoutId: turnout.turnoutId,
      name: turnout.name,
      blockName: block.name,
      x: turnoutX.get(turnout.turnoutId)!,
      dir: shape.face === 'west' ? 1 : -1,
      sy: shape.side === 'below' ? 1 : -1,
      selected: turnout.turnoutId === selectedTurnoutId,
      paired: mate !== undefined,
      sidingToX: mate !== undefined && shape.face === 'west' ? turnoutX.get(mate)! : null,
    };
  });

  // derived signals: with-list signals at the list-start end of their signal block, against-list at the other
  const indexOf = new Map(blocks.map((block, index) => [block.blockId, index]));
  const nameOf = new Map(blocks.map((block) => [block.blockId, block.name]));
  const signals = input.signals.flatMap((signal) => {
    const index = indexOf.get(signal.entranceBlockId);
    if (index === undefined) return [];
    const withList = signal.run === 'withList';
    return [{
      signalId: signal.signalId,
      name: signal.name,
      jx: withList ? joints[index] : joints[index + 1],
      k: (withList ? 1 : -1) as 1 | -1,
      sy: (signal.governs === 'eastward' ? 1 : -1) as 1 | -1,
      selected: !summaryMode && signal.signalId === input.selectedSignalId,
      issueCount: summaryMode ? 0 : input.issueCounts?.[signal.signalId] ?? 0,
      warned: input.warnedSignalIds?.includes(signal.signalId) ?? false,
      protects: signal.protectedBlockIds.map((id) => nameOf.get(id) ?? id).join(', '),
    }];
  });

  // ghost signals where a boundary has its signals turned off
  const ghosts = blocksMode
    ? blocks.flatMap((block, index) => {
      if (index === 0 || !block.joinedToPrevious) return [];
      const ghostSignals: SignalPosition[] = [{
        jx: joints[index], k: 1, sy: direction === 'eastward' ? 1 : -1,
      }];
      if (both) {
        const back = opposite(direction);
        ghostSignals.push({ jx: joints[index], k: -1, sy: back === 'eastward' ? 1 : -1 });
      }
      return [{ blockId: block.blockId, between: `${blocks[index - 1].name} and ${block.name}`, signals: ghostSignals }];
    })
    : [];

  return {
    width,
    height,
    railY,
    flip,
    gap: GAP,
    joints,
    shade,
    blocks: blocks.map((block, index) => ({
      blockId: block.blockId,
      name: block.name,
      cx: (joints[index] + joints[index + 1]) / 2,
    })),
    turnouts,
    signals,
    ghosts,
    ends: [
      { end: 'start', cx: (10 + joints[0] - GAP) / 2, label: input.endLabels.start },
      { end: 'end', cx: (joints[blocks.length] + GAP + width - 10) / 2, label: input.endLabels.end },
    ],
    arrows: geo,
    extra,
  };
}

/** The attention mark sits to the right of a signal's name (centred at `cx`), clear of its text. */
export function warningBeside(cx: number, baseline: number, name: string): { cx: number; cy: number } {
  return { cx: cx + (name.length * CHAR) / 2 + 10, cy: baseline - 3 };
}

/** Layout of a summary signal as a head of `signalType`; independent of its aspect. */
export function typedSignalLayout(
  model: TrackModel,
  signal: DrawnSignal,
  signalType: SignalType,
): TypedSignalLayout {
  const [w, h] = SIGNAL_HEAD_SIZE[signalType];
  // turned a quarter turn, the head's height lies along the mast
  const along = h * HEAD_SCALE;
  const across = w * HEAD_SCALE;
  const x0 = signal.jx - 22 * signal.k;
  const armX = x0 + POST_LENGTH * signal.k;
  const y = model.railY + signal.sy * HEAD_OFFSET;
  const cx = mirrorX(model, armX + (signal.k * along) / 2);
  const nameY = model.railY + (signal.sy > 0 ? 72 : -78);
  const labelY = nameY + 12;
  const nameWidth = signal.name.length * CHAR;
  const warning = warningBeside(cx, nameY, signal.name);
  const mast = { x0: mirrorX(model, x0), armX: mirrorX(model, armX), y };
  const textBox = (baseline: number, width: number): Rect => (
    { x: cx - width / 2, y: baseline - 8, width, height: LINE }
  );
  return {
    mast,
    head: { cx, cy: y, rotate: (model.flip ? -signal.k : signal.k) > 0 ? 90 : -90, scale: HEAD_SCALE },
    name: { x: cx, y: nameY },
    label: { x: cx, y: labelY },
    warning,
    boxes: {
      mast: { x: Math.min(mast.x0, mast.armX), y: y - 6, width: Math.abs(mast.armX - mast.x0), height: 12 },
      head: { x: cx - along / 2, y: y - across / 2, width: along, height: across },
      name: textBox(nameY, nameWidth),
      label: textBox(labelY, LABEL_CHARS * CHAR),
      warning: { x: warning.cx - 7, y: warning.cy - 7, width: 14, height: 14 },
    },
  };
}

/** Mirror an x coordinate for a westward list. */
export function mirrorX(model: TrackModel, x: number): number {
  return model.flip ? model.width - x : x;
}

/** Mirror a rectangle's left edge for a westward list. */
export function mirrorRect(model: TrackModel, x: number, width: number): number {
  return model.flip ? model.width - x - width : x;
}

/** Swap start/end text anchors for a westward list. */
export function mirrorAnchor(model: TrackModel, anchor: 'start' | 'middle' | 'end'): 'start' | 'middle' | 'end' {
  if (!model.flip || anchor === 'middle') return anchor;
  return anchor === 'start' ? 'end' : 'start';
}
