import { actorAreaTileBounds, type PreviewActorArea } from '../shared/actor-areas';
import { t } from '../shared/i18n/translator';
import {
  previewLegendLabels,
  type AggregatedSelectionLayer,
  type PreviewLayerLabel,
  type PreviewMaterial,
} from './preview-materials';

export const actorAreaPalette: readonly number[] = Object.freeze([
  0xff4d6d, 0xffc300, 0x00f5d4, 0x9b5de5, 0xf15bb5, 0xfee440, 0x00bbf9, 0xff8500, 0xa3ff12,
  0x80ffdb, 0xff006e, 0x6d8bff,
]);

export function actorAreaColor(number: number): number {
  const size = actorAreaPalette.length;
  const residue = ((number % size) + size) % size;
  return actorAreaPalette[(residue * 7) % size]!;
}

export interface ActorAreaPainter {
  material: PreviewMaterial | null;
  objectId: number | null;
}

export interface ActorAreaObjectRow {
  readonly kind: 'painter';
  readonly key: string;
  readonly number: number;
  readonly operationIndex: number;
  readonly layer: AggregatedSelectionLayer | null;
  readonly label: PreviewLayerLabel;
  readonly areas: readonly PreviewActorArea[];
  readonly count: number;
  readonly radii: readonly number[];
  readonly playerSlots: readonly number[];
  readonly neutral: boolean;
}

export interface ActorAreaHeading {
  readonly kind: 'heading';
  readonly key: string;
  readonly number: number;
  readonly color: number;
  readonly label: PreviewLayerLabel;
  readonly areas: readonly PreviewActorArea[];
  readonly count: number;
  readonly radii: readonly number[];
  readonly rows: readonly ActorAreaObjectRow[];
  readonly operationIndex: number;
  readonly notOnMap?: true;
}

export type ActorAreaListRow = ActorAreaHeading | ActorAreaObjectRow;

export interface ActorAreaList {
  readonly headings: readonly ActorAreaHeading[];
  readonly totalAreas: number;
  readonly listedAreas: number;
}

export function actorAreaList(input: {
  areas: readonly PreviewActorArea[];
  totalAreas: number;
  painterOf(area: PreviewActorArea): ActorAreaPainter;
  operationName(operationIndex: number): string;
}): ActorAreaList {
  const byNumber = new Map<
    number,
    Map<string, { painter: ActorAreaPainter; operationIndex: number; areas: PreviewActorArea[] }>
  >();
  for (const area of input.areas) {
    const painter = input.painterOf(area);
    const rowKey = `${area.operationIndex}:${painter.material?.identity ?? 'fixed'}`;
    let rows = byNumber.get(area.number);
    if (!rows) {
      rows = new Map();
      byNumber.set(area.number, rows);
    }
    let row = rows.get(rowKey);
    if (!row) {
      row = { painter, operationIndex: area.operationIndex, areas: [] };
      rows.set(rowKey, row);
    }
    row.areas.push(area);
  }
  const headings = [...byNumber.entries()]
    .sort(([left], [right]) => left - right)
    .map(([number, groups]): ActorAreaHeading => {
      const entries = [...groups.entries()];
      const layers = entries.flatMap(([rowKey, group]) =>
        group.painter.material
          ? [
              {
                count: group.areas.length,
                ids: group.painter.objectId === null ? [] : [group.painter.objectId],
                instances: [],
                key: `actor-area:${number}:${rowKey}`,
                kind: 'object' as const,
                material: group.painter.material,
                renderOrder: 0,
              } satisfies AggregatedSelectionLayer,
            ]
          : [],
      );
      const labels = previewLegendLabels(layers);
      const layerByKey = new Map(layers.map((layer) => [layer.key, layer]));
      const rows = entries.map(([rowKey, group]): ActorAreaObjectRow => {
        const key = `actor-area:${number}:${rowKey}`;
        const layer = layerByKey.get(key) ?? null;
        const slots = new Set<number>();
        let neutral = false;
        for (const area of group.areas) {
          if (area.playerSlot === null) neutral = true;
          else slots.add(area.playerSlot);
        }
        return {
          kind: 'painter',
          key,
          number,
          operationIndex: group.operationIndex,
          layer,
          label: layer
            ? labels.get(key)!
            : fixedSquareLabel(input.operationName(group.operationIndex)),
          areas: group.areas,
          count: group.areas.length,
          radii: distinctRadii(group.areas),
          playerSlots: [...slots].sort((left, right) => left - right),
          neutral,
        };
      });
      const areas = rows.flatMap((row) => row.areas);
      const radii = distinctRadii(areas);
      return {
        kind: 'heading',
        key: `actor-area:${number}`,
        number,
        color: actorAreaColor(number),
        label: headingLabel(number, radii),
        areas,
        count: areas.length,
        radii,
        rows,
        operationIndex: rows[0]!.operationIndex,
      };
    });
  return { headings, totalAreas: input.totalAreas, listedAreas: input.areas.length };
}

function distinctRadii(areas: readonly PreviewActorArea[]): number[] {
  return [...new Set(areas.map((area) => area.radius))].sort((left, right) => left - right);
}

export function actorAreaRadiusText(radii: readonly number[]): string {
  return radii.length === 1
    ? t('preview-panel.actor-areas.radius-detail', {
        radius: String(radii[0]),
        side: String(2 * radii[0]! + 1),
      })
    : t('preview-panel.actor-areas.radii-detail', { radii: radii.join(', ') });
}

function headingLabel(number: number, radii: readonly number[]): PreviewLayerLabel {
  const name = t('preview-panel.actor-areas.heading', { number: String(number) });
  const radius = t('preview-panel.actor-areas.heading-radius', { radius: radii.join(', ') });
  const details = [actorAreaRadiusText(radii)];
  return {
    name,
    fullName: t('preview-panel.actor-areas.heading-full', { number: String(number) }),
    nameMuted: false,
    owner: null,
    disambiguation: radius,
    details,
    nameSource: null,
    description: `${name} ${radius}`,
  };
}

function fixedSquareLabel(operationName: string): PreviewLayerLabel {
  const name = operationName || 'create_actor_area';
  return {
    name,
    fullName: name,
    nameMuted: false,
    owner: null,
    disambiguation: null,
    details: [t('preview-panel.actor-areas.fixed-square')],
    nameSource: null,
    description: name,
  };
}

export function withAreasNotOnMap(
  headings: readonly ActorAreaHeading[],
  numbers: readonly number[],
): readonly ActorAreaHeading[] {
  const painted = new Set(headings.map((heading) => heading.number));
  const missing = [...new Set(numbers)].filter((number) => !painted.has(number));
  if (missing.length === 0) return headings;
  const added = missing.map((number): ActorAreaHeading => {
    const name = t('preview-panel.actor-areas.heading', { number: String(number) });
    const note = t('preview-panel.actor-areas.not-on-map');
    return {
      kind: 'heading',
      key: `actor-area:${number}`,
      number,
      color: actorAreaColor(number),
      label: {
        name,
        fullName: t('preview-panel.actor-areas.heading-full', { number: String(number) }),
        nameMuted: true,
        owner: null,
        disambiguation: note,
        details: [note],
        nameSource: null,
        description: `${name} ${note}`,
      },
      areas: [],
      count: 0,
      radii: [],
      rows: [],
      operationIndex: -1,
      notOnMap: true,
    };
  });
  return [...headings, ...added].sort((left, right) => left.number - right.number);
}

export const noHiddenActorAreas: ReadonlySet<number> = new Set();

export function withActorAreaVisibility(
  hidden: ReadonlySet<number>,
  numbers: readonly number[],
  target: number | 'all',
  visible: boolean,
): ReadonlySet<number> {
  if (target === 'all') {
    if (visible) return hidden.size === 0 ? hidden : noHiddenActorAreas;
    return numbers.every((number) => hidden.has(number))
      ? hidden
      : new Set([...hidden, ...numbers]);
  }
  if (hidden.has(target) !== visible) return hidden;
  const next = new Set(hidden);
  if (visible) next.delete(target);
  else next.add(target);
  return next.size === 0 ? noHiddenActorAreas : next;
}

export function everyActorAreaHidden(
  hidden: ReadonlySet<number>,
  numbers: readonly number[],
): boolean {
  return numbers.length > 0 && numbers.every((number) => hidden.has(number));
}

export function shownActorAreas(
  areas: readonly PreviewActorArea[],
  hidden: ReadonlySet<number>,
): readonly PreviewActorArea[] {
  return hidden.size === 0 ? areas : areas.filter((area) => !hidden.has(area.number));
}

export function actorAreaListRows(headings: readonly ActorAreaHeading[]): ActorAreaListRow[] {
  return headings.flatMap((heading) => [heading, ...heading.rows]);
}

function filterText(text: string): string {
  return text.toLocaleLowerCase().replaceAll('_', ' ');
}

function labelText(label: PreviewLayerLabel): string {
  return [label.name, label.owner ?? '', label.disambiguation ?? '', label.description].join(' ');
}

function termMatches(term: string, text: string): boolean {
  if (!/^\d+$/u.test(term)) return text.includes(term);
  const numbers: readonly string[] = text.match(/\d+/gu) ?? [];
  return numbers.includes(term);
}

export function filterActorAreaList(
  headings: readonly ActorAreaHeading[],
  filter: string,
): readonly ActorAreaHeading[] {
  const terms = filterText(filter).split(/\s+/u).filter(Boolean);
  if (terms.length === 0) return headings;
  return headings.flatMap((heading) => {
    const headingText = filterText(`${labelText(heading.label)} ${heading.number}`);
    if (terms.every((term) => termMatches(term, headingText))) return [heading];
    const rows = heading.rows.filter((row) => {
      const text = `${headingText} ${filterText(labelText(row.label))}`;
      return terms.every((term) => termMatches(term, text));
    });
    return rows.length > 0 ? [{ ...heading, rows }] : [];
  });
}

const rowTiles = new WeakMap<object, { width: number; height: number; tiles: readonly number[] }>();

export function actorAreaRowTiles(
  row: { readonly areas: readonly PreviewActorArea[] },
  width: number,
  height: number,
): readonly number[] {
  const kept = rowTiles.get(row);
  if (kept && kept.width === width && kept.height === height) return kept.tiles;
  const tiles = new Set<number>();
  for (const area of row.areas) {
    const bounds = actorAreaTileBounds(area, width, height);
    if (!bounds) continue;
    for (let y = bounds.minimumY; y <= bounds.maximumY; y += 1) {
      for (let x = bounds.minimumX; x <= bounds.maximumX; x += 1) tiles.add(y * width + x);
    }
  }
  const sorted = [...tiles].sort((left, right) => left - right);
  rowTiles.set(row, { width, height, tiles: sorted });
  return sorted;
}

export function markedActorAreaKeys(
  headings: readonly ActorAreaHeading[],
  operations: ReadonlySet<number>,
  numbers: ReadonlySet<number>,
): ReadonlySet<string> {
  const marked = new Set<string>();
  if (operations.size === 0 && numbers.size === 0) return marked;
  for (const heading of headings) {
    let paints = false;
    for (const row of heading.rows) {
      if (!operations.has(row.operationIndex)) continue;
      marked.add(row.key);
      paints = true;
    }
    if (paints || numbers.has(heading.number)) marked.add(heading.key);
  }
  return marked;
}

function withoutComments(text: string): string {
  return text.replace(/\/\*[\s\S]*?(?:\*\/|$)/gu, (comment) => ' '.repeat(comment.length));
}

export function rmsIntegerConstants(text: string): ReadonlyMap<string, number> {
  const constants = new Map<string, number>();
  for (const match of withoutComments(text).matchAll(/#const\s+(\S+)\s+(-?\d+)(?!\S)/gu)) {
    constants.set(match[1]!, Number.parseInt(match[2]!, 10));
  }
  return constants;
}

export function actorAreaNumbersInSource(
  text: string,
  constants: ReadonlyMap<string, number>,
): number[] {
  const numbers = new Set<number>();
  const add = (token: string | undefined) => {
    if (token === undefined) return;
    const value = /^-?\d+$/u.test(token) ? Number.parseInt(token, 10) : constants.get(token);
    if (value !== undefined && Number.isSafeInteger(value)) numbers.add(value);
  };
  const plain = withoutComments(text);
  for (const match of plain.matchAll(
    /(?<![\w#])(?:actor_area|avoid_actor_area|actor_area_to_place_in)\s+(\S+)/gu,
  )) {
    add(match[1]);
  }
  for (const match of plain.matchAll(/(?<![\w#])create_actor_area\s+\S+\s+\S+\s+(\S+)/gu)) {
    add(match[1]);
  }
  return [...numbers].sort((left, right) => left - right);
}

const decoder = new TextDecoder();

export function utf8Range(bytes: Uint8Array, start: number, end: number): string {
  const from = Math.max(0, Math.min(start, bytes.byteLength));
  const to = Math.max(from, Math.min(end, bytes.byteLength));
  return decoder.decode(bytes.subarray(from, to));
}
