export const actorAreaRecordBytes = 24;

export const maximumActorAreaRecords = 65_536;

const noPlayerSlot = 0xff;

export interface PreviewActorAreaColumn {
  totalAreas: number;
  recordsLe: Uint8Array;
}

export interface PreviewActorArea {
  number: number;
  x: number;
  y: number;
  radius: number;
  operationIndex: number;
  playerSlot: number | null;
}

export function toActorAreaColumn(
  column: { totalAreas: number; recordsLe: Uint8Array } | undefined,
  operationCount: number,
): PreviewActorAreaColumn | undefined {
  if (!column || column.totalAreas < 1) return undefined;
  const { recordsLe } = column;
  if (recordsLe.byteLength % actorAreaRecordBytes !== 0) return undefined;
  const count = recordsLe.byteLength / actorAreaRecordBytes;
  if (count > maximumActorAreaRecords || count > column.totalAreas) return undefined;
  const view = new DataView(recordsLe.buffer, recordsLe.byteOffset, recordsLe.byteLength);
  for (let index = 0; index < count; index += 1) {
    const offset = index * actorAreaRecordBytes;
    const slot = view.getUint8(offset + 20);
    if (
      view.getUint32(offset + 16, true) >= operationCount ||
      (slot > 8 && slot !== noPlayerSlot) ||
      view.getUint8(offset + 21) !== 0 ||
      view.getUint8(offset + 22) !== 0 ||
      view.getUint8(offset + 23) !== 0
    ) {
      return undefined;
    }
  }
  return { totalAreas: column.totalAreas, recordsLe: Uint8Array.from(recordsLe) };
}

export function decodeActorAreas(column: PreviewActorAreaColumn): PreviewActorArea[] {
  const { recordsLe } = column;
  const view = new DataView(recordsLe.buffer, recordsLe.byteOffset, recordsLe.byteLength);
  const areas: PreviewActorArea[] = [];
  for (
    let offset = 0;
    offset + actorAreaRecordBytes <= recordsLe.byteLength;
    offset += actorAreaRecordBytes
  ) {
    const slot = view.getUint8(offset + 20);
    areas.push({
      number: view.getInt32(offset, true),
      x: view.getInt32(offset + 4, true),
      y: view.getInt32(offset + 8, true),
      radius: view.getInt32(offset + 12, true),
      operationIndex: view.getUint32(offset + 16, true),
      playerSlot: slot === noPlayerSlot ? null : slot,
    });
  }
  return areas;
}

export function actorAreaTileBounds(
  area: Pick<PreviewActorArea, 'x' | 'y' | 'radius'>,
  width: number,
  height: number,
): { minimumX: number; maximumX: number; minimumY: number; maximumY: number } | null {
  if (area.radius < 0) return null;
  const minimumX = Math.max(0, area.x - area.radius);
  const maximumX = Math.min(width - 1, area.x + area.radius);
  const minimumY = Math.max(0, area.y - area.radius);
  const maximumY = Math.min(height - 1, area.y + area.radius);
  if (minimumX > maximumX || minimumY > maximumY) return null;
  return { minimumX, maximumX, minimumY, maximumY };
}
