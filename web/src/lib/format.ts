/** 后台视图共用的展示格式化工具。 */

/** 字节数转可读体积。 */
export function fmtBytes(bytes: number | null | undefined): string {
  const value = Number(bytes ?? 0);
  if (!value || value < 0) return '0 B';
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  let index = 0;
  let rest = value;
  while (rest >= 1024 && index < units.length - 1) {
    rest /= 1024;
    index += 1;
  }
  return `${index === 0 ? Math.round(rest) : rest.toFixed(1)} ${units[index]}`;
}

function pad(value: number): string {
  return value < 10 ? `0${value}` : String(value);
}

/** Unix 秒 → 本地 `YYYY-MM-DD HH:mm`。 */
export function fmtTime(seconds: number | null | undefined): string {
  if (!seconds) return '—';
  const date = new Date(Number(seconds) * 1000);
  if (Number.isNaN(date.getTime())) return '—';
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/** Unix 秒 → 本地 `YYYY-MM-DD`。 */
export function fmtDate(seconds: number | null | undefined): string {
  if (!seconds) return '—';
  const date = new Date(Number(seconds) * 1000);
  if (Number.isNaN(date.getTime())) return '—';
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

export interface TextPart {
  text: string;
  hit: boolean;
}

/** 按关键字切分文本，命中片段标记 hit，供日志高亮渲染。 */
export function splitHighlight(text: string, keyword: string): TextPart[] {
  const needle = keyword.trim();
  if (!needle) return [{ text, hit: false }];
  const lowerText = text.toLowerCase();
  const lowerNeedle = needle.toLowerCase();
  const parts: TextPart[] = [];
  let cursor = 0;
  while (cursor < text.length) {
    const found = lowerText.indexOf(lowerNeedle, cursor);
    if (found === -1) {
      parts.push({ text: text.slice(cursor), hit: false });
      break;
    }
    if (found > cursor) parts.push({ text: text.slice(cursor, found), hit: false });
    parts.push({ text: text.slice(found, found + needle.length), hit: true });
    cursor = found + needle.length;
  }
  return parts.length ? parts : [{ text, hit: false }];
}

/** 错误对象转可读文案。 */
export function errorText(error: unknown, fallback = '操作失败'): string {
  if (error instanceof Error && error.message) return error.message;
  return fallback;
}
