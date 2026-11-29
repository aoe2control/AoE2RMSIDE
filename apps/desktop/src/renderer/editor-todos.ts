import type { SessionArchivedTodo, SessionTodoArchive } from '../shared/api';

export const addTodoActionId = 'rmside.addTodo';

export const maximumTodoFiles = 64;
export const maximumTodosPerFile = 500;
export const maximumTodoTextLength = 500;
export const maximumArchivedTodoFiles = 256;
export const maximumArchivedTodosPerFile = 200;

export interface TodoPosition {
  line: number;
  character: number;
}

export interface TodoRange {
  start: TodoPosition;
  end: TodoPosition;
}

export interface EditorTodo {
  text: string;
  marker: TodoRange;
  removal: TodoRange;
}

export interface EditorTodoFile {
  uri: string;
  name: string;
  readOnly: boolean;
  todos: EditorTodo[];
}

function isCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 10_000_000;
}

function rangeOf(value: unknown): TodoRange | null {
  const range = value as { start?: Partial<TodoPosition>; end?: Partial<TodoPosition> } | null;
  const start = range?.start;
  const end = range?.end;
  if (
    !start ||
    !end ||
    !isCount(start.line) ||
    !isCount(start.character) ||
    !isCount(end.line) ||
    !isCount(end.character) ||
    end.line < start.line ||
    (end.line === start.line && end.character < start.character)
  ) {
    return null;
  }
  return {
    start: { line: start.line, character: start.character },
    end: { line: end.line, character: end.character },
  };
}

export function todosFromLsp(value: unknown): EditorTodoFile[] {
  const files = (value as { files?: unknown } | null)?.files;
  if (!Array.isArray(files)) return [];
  const read: EditorTodoFile[] = [];
  const uris = new Set<string>();
  for (const entry of files.slice(0, maximumTodoFiles)) {
    const file = entry as Partial<Record<'uri' | 'name' | 'readOnly' | 'todos', unknown>> | null;
    if (
      !file ||
      typeof file.uri !== 'string' ||
      file.uri.length === 0 ||
      file.uri.length > 4096 ||
      uris.has(file.uri) ||
      typeof file.name !== 'string' ||
      !Array.isArray(file.todos)
    ) {
      continue;
    }
    uris.add(file.uri);
    const todos: EditorTodo[] = [];
    for (const todoEntry of file.todos.slice(0, maximumTodosPerFile)) {
      const todo = todoEntry as Partial<Record<'text' | 'marker' | 'removal', unknown>> | null;
      const marker = rangeOf(todo?.marker);
      const removal = rangeOf(todo?.removal);
      if (!todo || typeof todo.text !== 'string' || !marker || !removal) continue;
      todos.push({ text: todo.text.slice(0, maximumTodoTextLength), marker, removal });
    }
    read.push({
      uri: file.uri,
      name: file.name.slice(0, 260),
      readOnly: file.readOnly === true,
      todos,
    });
  }
  return read;
}

export function todoCommentText(
  language: 'rms' | 'xs',
  todo = '',
): { text: string; caret: number } {
  const line = todo.replace(/[\r\n]+/gu, ' ');
  const text = language === 'rms' ? line.replaceAll('*/', '* /') : line;
  return language === 'xs'
    ? { text: `// TODO: ${text}`, caret: 9 + text.length }
    : { text: `/* TODO: ${text} */`, caret: 9 + text.length };
}

export function todoInsertion(
  lineText: string,
  language: 'rms' | 'xs',
  todo = '',
): { text: string; caretColumn: number } {
  const indentation = /^[ \t]*/u.exec(lineText)?.[0] ?? '';
  const comment = todoCommentText(language, todo);
  return { text: indentation + comment.text, caretColumn: indentation.length + comment.caret };
}

export function todoCaretCharacter(lineText: string, markerEnd: number): number {
  const next = lineText.charAt(markerEnd);
  return next === ' ' || next === '\t' ? markerEnd + 1 : markerEnd;
}

export type ArchivedTodo = SessionArchivedTodo;

type Listener = () => void;

function validEntry(entry: unknown): entry is SessionArchivedTodo {
  const saved = entry as Partial<SessionArchivedTodo> | null;
  return (
    !!saved &&
    typeof saved.text === 'string' &&
    saved.text.length <= maximumTodoTextLength &&
    isCount(saved.line) &&
    typeof saved.archivedAt === 'number' &&
    Number.isFinite(saved.archivedAt) &&
    saved.archivedAt >= 0
  );
}

export class TodoArchiveStore {
  private readonly archives = new Map<string, ArchivedTodo[]>();
  private readonly listeners = new Set<Listener>();
  private revision = 0;

  subscribe(listener: Listener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  currentRevision(): number {
    return this.revision;
  }

  entriesOf(documentKey: string): readonly ArchivedTodo[] {
    return this.archives.get(documentKey) ?? [];
  }

  archive(documentKey: string, todo: { text: string; line: number }, now: number): void {
    const text = todo.text.slice(0, maximumTodoTextLength);
    const entries = [
      { text, line: todo.line, archivedAt: now },
      ...this.entriesOf(documentKey).filter(
        (entry) => entry.text !== text || entry.line !== todo.line,
      ),
    ].slice(0, maximumArchivedTodosPerFile);
    this.archives.delete(documentKey);
    this.archives.set(documentKey, entries);
    while (this.archives.size > maximumArchivedTodoFiles) {
      const oldest = this.archives.keys().next().value;
      if (oldest === undefined) break;
      this.archives.delete(oldest);
    }
    this.changed();
  }

  delete(documentKey: string, index: number): void {
    const entries = this.archives.get(documentKey);
    if (!entries || index < 0 || index >= entries.length) return;
    const left = entries.filter((_, position) => position !== index);
    if (left.length === 0) this.archives.delete(documentKey);
    else this.archives.set(documentKey, left);
    this.changed();
  }

  deleteAll(documentKeys: readonly string[]): void {
    let changed = false;
    for (const key of documentKeys) changed = this.archives.delete(key) || changed;
    if (changed) this.changed();
  }

  snapshot(isSaved: (documentKey: string) => boolean): SessionTodoArchive[] {
    return [...this.archives]
      .filter(([uri, entries]) => entries.length > 0 && isSaved(uri))
      .map(([uri, entries]) => ({ uri, entries: entries.map((entry) => ({ ...entry })) }));
  }

  restore(saved: readonly SessionTodoArchive[]): void {
    this.archives.clear();
    for (const archive of saved.slice(-maximumArchivedTodoFiles)) {
      if (typeof archive?.uri !== 'string' || !Array.isArray(archive.entries)) continue;
      const entries = archive.entries
        .filter(validEntry)
        .slice(0, maximumArchivedTodosPerFile)
        .map((entry) => ({ text: entry.text, line: entry.line, archivedAt: entry.archivedAt }));
      if (entries.length > 0) this.archives.set(archive.uri, entries);
    }
    this.changed();
  }

  private changed(): void {
    this.revision += 1;
    for (const listener of [...this.listeners]) listener();
  }
}

export const todoArchiveStore = new TodoArchiveStore();
