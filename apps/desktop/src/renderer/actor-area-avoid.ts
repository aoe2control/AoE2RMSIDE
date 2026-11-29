import type { ActorAreaRange } from './actor-area-blocks';

export const avoidActorAreasActionId = 'rmside.avoidActorAreas';

export const cursorInObjectBlockContextKey = 'rmsideCursorInObjectBlock';

export const maximumAvoidEntries = 4096;

export interface AvoidTextEdit {
  range: ActorAreaRange;
  newText: string;
}

export interface ActorAreaAvoidAnswer {
  block: ActorAreaRange;
  avoided: ReadonlyMap<number, readonly AvoidTextEdit[]>;
  all: readonly AvoidTextEdit[];
  insert: { range: ActorAreaRange; prefix: string; suffix: string };
}

export interface ActorAreaAvoidState extends ActorAreaAvoidAnswer {
  uri: string;
  version: number;
}

function isPosition(value: unknown): boolean {
  const position = value as { line?: unknown; character?: unknown } | null;
  return (
    typeof position === 'object' &&
    position !== null &&
    Number.isSafeInteger(position.line) &&
    Number.isSafeInteger(position.character) &&
    (position.line as number) >= 0 &&
    (position.character as number) >= 0
  );
}

function isRange(value: unknown): value is ActorAreaRange {
  const range = value as { start?: unknown; end?: unknown } | null;
  return (
    typeof range === 'object' && range !== null && isPosition(range.start) && isPosition(range.end)
  );
}

function edits(value: unknown): AvoidTextEdit[] | null {
  if (!Array.isArray(value) || value.length > maximumAvoidEntries) return null;
  const read: AvoidTextEdit[] = [];
  for (const entry of value as unknown[]) {
    const edit = entry as { range?: unknown; newText?: unknown } | null;
    if (typeof edit !== 'object' || edit === null || !isRange(edit.range)) return null;
    if (typeof edit.newText !== 'string' || edit.newText.length > 256) return null;
    read.push({ range: edit.range, newText: edit.newText });
  }
  return read;
}

export function actorAreaAvoidFromLsp(result: unknown): ActorAreaAvoidAnswer | null {
  const answer = result as {
    block?: unknown;
    avoided?: unknown;
    all?: { remove?: unknown } | null;
    insert?: { range?: unknown; prefix?: unknown; suffix?: unknown } | null;
  } | null;
  if (typeof answer !== 'object' || answer === null || !isRange(answer.block)) return null;
  const { insert } = answer;
  if (
    typeof insert !== 'object' ||
    insert === null ||
    !isRange(insert.range) ||
    typeof insert.prefix !== 'string' ||
    typeof insert.suffix !== 'string' ||
    insert.prefix.length > 256 ||
    insert.suffix.length > 256
  ) {
    return null;
  }
  const all = edits(answer.all?.remove);
  if (!all || !Array.isArray(answer.avoided) || answer.avoided.length > maximumAvoidEntries) {
    return null;
  }
  const avoided = new Map<number, AvoidTextEdit[]>();
  for (const entry of answer.avoided as unknown[]) {
    const avoid = entry as { number?: unknown; remove?: unknown } | null;
    if (typeof avoid !== 'object' || avoid === null) return null;
    const remove = edits(avoid.remove);
    if (!Number.isSafeInteger(avoid.number) || !remove || remove.length === 0) return null;
    avoided.set(avoid.number as number, remove);
  }
  return {
    block: answer.block,
    avoided,
    all,
    insert: { range: insert.range, prefix: insert.prefix, suffix: insert.suffix },
  };
}

export type AvoidTarget = number | 'all';

export function actorAreaAvoidEdits(
  state: ActorAreaAvoidAnswer,
  target: AvoidTarget,
  avoid: boolean,
): readonly AvoidTextEdit[] | null {
  const written = target === 'all' ? state.all : (state.avoided.get(target) ?? []);
  if (!avoid) return written.length > 0 ? written : null;
  if (written.length > 0) return null;
  const line = target === 'all' ? 'avoid_all_actor_areas' : `avoid_actor_area ${target}`;
  return [
    {
      range: state.insert.range,
      newText: `${state.insert.prefix}${line}${state.insert.suffix}`,
    },
  ];
}

type Listener = () => void;

export class ActorAreaAvoidStore {
  #state: ActorAreaAvoidState | null = null;
  #showRequests = 0;
  #listeners = new Set<Listener>();
  #apply: ((state: ActorAreaAvoidState, edits: readonly AvoidTextEdit[]) => boolean) | null = null;

  readonly subscribe = (listener: Listener): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  readonly getState = (): ActorAreaAvoidState | null => this.#state;

  readonly getShowRequests = (): number => this.#showRequests;

  publish(state: ActorAreaAvoidState | null): void {
    if (state === this.#state || (state === null && this.#state === null)) return;
    this.#state = state;
    this.#emit();
  }

  requestShow(): void {
    this.#showRequests += 1;
    this.#emit();
  }

  setApplier(
    apply: ((state: ActorAreaAvoidState, edits: readonly AvoidTextEdit[]) => boolean) | null,
  ): void {
    this.#apply = apply;
  }

  toggle(target: AvoidTarget, avoid: boolean): boolean {
    const state = this.#state;
    if (!state || !this.#apply) return false;
    const changes = actorAreaAvoidEdits(state, target, avoid);
    return changes ? this.#apply(state, changes) : false;
  }

  #emit(): void {
    for (const listener of [...this.#listeners]) listener();
  }
}
