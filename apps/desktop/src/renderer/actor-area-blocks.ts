export const assignActorAreaActionId = 'rmside.assignActorArea';

export const cursorAssignsActorAreaContextKey = 'rmsideCursorAssignsActorArea';

export const maximumActorAreaBlocks = 4096;

export interface ActorAreaPosition {
  line: number;
  character: number;
}

export interface ActorAreaRange {
  start: ActorAreaPosition;
  end: ActorAreaPosition;
}

export interface ActorAreaAssignment {
  number: number;
  range: ActorAreaRange;
  newText: string;
}

export interface ActorAreaBlock {
  range: ActorAreaRange;
  assign: ActorAreaAssignment | null;
}

function isPosition(value: unknown): value is ActorAreaPosition {
  const position = value as Partial<ActorAreaPosition> | null;
  return (
    typeof position === 'object' &&
    position !== null &&
    Number.isSafeInteger(position.line) &&
    Number.isSafeInteger(position.character) &&
    position.line! >= 0 &&
    position.character! >= 0
  );
}

function isRange(value: unknown): value is ActorAreaRange {
  const range = value as Partial<ActorAreaRange> | null;
  return (
    typeof range === 'object' && range !== null && isPosition(range.start) && isPosition(range.end)
  );
}

function assignment(value: unknown): ActorAreaAssignment | null {
  const assign = value as {
    number?: unknown;
    edit?: { range?: unknown; newText?: unknown } | null;
  } | null;
  if (typeof assign !== 'object' || assign === null) return null;
  const { number, edit } = assign;
  if (
    typeof number !== 'number' ||
    !Number.isSafeInteger(number) ||
    number < 1 ||
    typeof edit !== 'object' ||
    edit === null ||
    !isRange(edit.range) ||
    typeof edit.newText !== 'string' ||
    edit.newText.length > 256
  ) {
    return null;
  }
  return { number, range: edit.range, newText: edit.newText };
}

export function actorAreaBlocksFromLsp(result: unknown): ActorAreaBlock[] {
  const blocks = (result as { blocks?: unknown } | null)?.blocks;
  if (!Array.isArray(blocks)) return [];
  return blocks.slice(0, maximumActorAreaBlocks).flatMap((entry: unknown) => {
    const block = entry as { range?: unknown; assign?: unknown } | null;
    if (typeof block !== 'object' || block === null || !isRange(block.range)) return [];
    return [{ range: block.range, assign: assignment(block.assign) }];
  });
}

function before(left: ActorAreaPosition, right: ActorAreaPosition): boolean {
  return left.line < right.line || (left.line === right.line && left.character < right.character);
}

export function actorAreaBlockAt(
  blocks: readonly ActorAreaBlock[],
  position: ActorAreaPosition,
): ActorAreaBlock | null {
  return (
    blocks.find(
      (block) => !before(position, block.range.start) && before(position, block.range.end),
    ) ?? null
  );
}
