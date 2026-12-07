/**
 * 自制图标集：统一 24×24 视框、1.75 描边、圆头圆角连接。
 * 只用 path/circle/rect 原语，禁用 Unicode 字符当图标。
 */

import { appUrl } from './appPath';

export const iconPaths = {
  search: '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.6-3.6"/>',
  close: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.5 1.4M17.6 17.6l1.5 1.4M2 12h2M20 12h2M6.4 17.6 4.9 19M19.1 4.9l-1.5 1.4"/>',
  moon: '<path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8Z"/>',
  monitor: '<rect x="2.5" y="3.5" width="19" height="13" rx="2"/><path d="M8.5 20.5h7M12 16.5v4"/>',
  sliders: '<path d="M5 21v-7M5 10V3M12 21v-9M12 8V3M19 21v-5M19 12V3"/><path d="M2.5 14h5M9.5 8h5M16.5 16h5"/>',
  external:
    '<path d="M14 4h6v6"/><path d="M20 4 11 13"/><path d="M18 14v4.5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6H10"/>',
  star: '<path d="m12 3.6 2.7 5.5 6.1.9-4.4 4.3 1 6.1-5.4-2.9-5.4 2.9 1-6.1L3.2 10l6.1-.9Z"/>',
  folder:
    '<path d="M3.5 7.5a2 2 0 0 1 2-2h3.4l2 2.2h7.6a2 2 0 0 1 2 2v8.8a2 2 0 0 1-2 2H5.5a2 2 0 0 1-2-2Z"/>',
  grid: '<rect x="3.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.5"/>',
  inbox:
    '<path d="M3.5 12.5h4l1.5 2.5h6l1.5-2.5h4"/><path d="M5.5 5h13l2 7.5v5a1.5 1.5 0 0 1-1.5 1.5H5a1.5 1.5 0 0 1-1.5-1.5v-5Z"/>',
  check: '<path d="m4.5 12.5 5 5 10-10"/>',
  alert: '<path d="M12 3.8 2.8 19.5h18.4Z"/><path d="M12 9v4.5M12 16.6h.01"/>',
  refresh: '<path d="M20.5 12a8.5 8.5 0 1 1-2.6-6.1"/><path d="M20.5 4v5h-5"/>',
  logout:
    '<path d="M9.5 20.5H5.5A1.5 1.5 0 0 1 4 19V5a1.5 1.5 0 0 1 1.5-1.5h4"/><path d="m16 8 4 4-4 4"/><path d="M20 12H9.5"/>',
  chevronDown: '<path d="m6.5 9.5 5.5 5.5 5.5-5.5"/>',
  link: '<path d="M10.5 13.5a4 4 0 0 0 5.7 0l2.3-2.3a4 4 0 0 0-5.7-5.7L11.4 6.9"/><path d="M13.5 10.5a4 4 0 0 0-5.7 0L5.5 12.8a4 4 0 0 0 5.7 5.7l1.4-1.4"/>',
  shield: '<path d="M12 21s7-3.2 7-9V5.6L12 3 5 5.6V12c0 5.8 7 9 7 9Z"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  arrowRight: '<path d="M4.5 12h15"/><path d="m13.5 6 6 6-6 6"/>',
  home: '<path d="m3.5 11 8.5-7.2 8.5 7.2"/><path d="M6 10v9.5h12V10"/>',
  keyboard:
    '<rect x="2.5" y="6.5" width="19" height="11" rx="2"/><path d="M6.5 10h.01M10 10h.01M13.5 10h.01M17 10h.01M8 14h8"/>',
  sparkles:
    '<path d="M12 4.5 13.4 9l4.5 1.4-4.5 1.4L12 16.3l-1.4-4.5L6.1 10.4 10.6 9Z"/><path d="m18.5 15.5.7 2 2 .7-2 .7-.7 2-.7-2-2-.7 2-.7Z"/>',
  globe: '<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17"/><path d="M12 3.5c2.5 2.4 3.8 5.3 3.8 8.5s-1.3 6.1-3.8 8.5c-2.5-2.4-3.8-5.3-3.8-8.5S9.5 5.9 12 3.5Z"/>',
  eye: '<path d="M2.5 12S6 6 12 6s9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6Z"/><circle cx="12" cy="12" r="2.8"/>',
  clock: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>',
  menu: '<path d="M4 7h16M4 12h16M4 17h16"/>',
  cursor: '<path d="M5.5 3.8 19 9.6l-5.4 1.9-1.9 5.4Z"/>',
  user: '<circle cx="12" cy="8.5" r="3.8"/><path d="M4.5 20.5a7.5 7.5 0 0 1 15 0"/>',
  lock: '<rect x="4.5" y="10.5" width="15" height="10" rx="2"/><path d="M8 10.5V7.8a4 4 0 0 1 8 0v2.7"/>',
  briefcase:
    '<rect x="2.8" y="7.5" width="18.4" height="12.2" rx="2"/><path d="M9 7.5V6a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v1.5"/><path d="M2.8 12.5h18.4"/>',
  book: '<path d="M5 4.5h9.5a2.5 2.5 0 0 1 2.5 2.5v12.5H7.5A2.5 2.5 0 0 1 5 17Z"/><path d="M5 17a2.5 2.5 0 0 1 2.5-2.5H17"/>',
  wrench:
    '<path d="M15.2 3.6a5.2 5.2 0 0 0-4.8 7.1L3.9 17.2a2 2 0 0 0 2.8 2.8l6.5-6.5a5.2 5.2 0 0 0 6.9-6.6L17 9.9l-2.8-2.8 3.1-3.1a5.2 5.2 0 0 0-2.1-.4Z"/>',
  play: '<path d="M8 5.2 19 12 8 18.8Z"/>',
  coffee:
    '<path d="M4 8.6h12.4v5.6a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5Z"/><path d="M16.4 9.6h1.7a2.5 2.5 0 0 1 0 5h-1.7"/><path d="M7.4 6.2c0-1 1.1-1.3 1.1-2.3"/><path d="M11.4 6.2c0-1 1.1-1.3 1.1-2.3"/>',
  code: '<path d="m8.5 8.5-4 3.5 4 3.5"/><path d="m15.5 8.5 4 3.5-4 3.5"/><path d="m13.2 5.5-2.4 13"/>',
  image:
    '<rect x="3.2" y="4.5" width="17.6" height="15" rx="2"/><circle cx="8.6" cy="9.6" r="1.6"/><path d="m4 17.5 4.8-4.3 3.4 3 3-2.6 5 4.4"/>',
  trash:
    '<path d="M4 7h16"/><path d="M9.5 7V4.5h5V7"/><path d="m6.5 7 1 13h9l1-13"/><path d="M10 11v5.5M14 11v5.5"/>',
  pencil:
    '<path d="M4 20h4L18.5 9.5l-4-4L4 16Z"/><path d="m13.5 6.5 4 4"/>',
  download: '<path d="M12 3.5v11.5"/><path d="m7.5 10.5 4.5 4.5 4.5-4.5"/><path d="M4.5 20.5h15"/>',
  upload: '<path d="M12 20.5V9"/><path d="m7.5 13.5 4.5-4.5 4.5 4.5"/><path d="M4.5 3.5h15"/>',
  chevronLeft: '<path d="m14.5 6-6 6 6 6"/>',
  chevronRight: '<path d="m9.5 6 6 6-6 6"/>',
  arrowUp: '<path d="M12 20V4.5"/><path d="m5.5 11 6.5-6.5L18.5 11"/>',
  arrowDown: '<path d="M12 4v15.5"/><path d="M5.5 13l6.5 6.5L18.5 13"/>',
  database:
    '<ellipse cx="12" cy="6" rx="7.5" ry="3"/><path d="M4.5 6v12c0 1.66 3.36 3 7.5 3s7.5-1.34 7.5-3V6"/><path d="M4.5 12c0 1.66 3.36 3 7.5 3s7.5-1.34 7.5-3"/>',
  archive:
    '<rect x="3.5" y="4.5" width="17" height="4.5" rx="1.5"/><path d="M5 9v9.5c0 .83.67 1.5 1.5 1.5h11c.83 0 1.5-.67 1.5-1.5V9"/><path d="M10 13h4"/>',
  file: '<path d="M13.5 3.5H7A1.5 1.5 0 0 0 5.5 5v14A1.5 1.5 0 0 0 7 20.5h10a1.5 1.5 0 0 0 1.5-1.5V8.5Z"/><path d="M13.5 3.5v5h5"/>',
  terminal: '<rect x="2.8" y="4" width="18.4" height="16" rx="2.2"/><path d="m7 10 2.5 2.5L7 15"/><path d="M12.5 15.5h4.5"/>',
  grip: '<circle cx="9" cy="6" r="1.2"/><circle cx="15" cy="6" r="1.2"/><circle cx="9" cy="12" r="1.2"/><circle cx="15" cy="12" r="1.2"/><circle cx="9" cy="18" r="1.2"/><circle cx="15" cy="18" r="1.2"/>'
} as const;

export type IconName = keyof typeof iconPaths;

/** 内置图标键清单，供后台图标选择面板按顺序铺开。 */
export const ICON_KEYS = Object.keys(iconPaths) as IconName[];

/** 分类图标键是内置图标名时返回它，否则返回 null。 */
export function builtinIconName(key: string | null | undefined): IconName | null {
  const name = (key ?? '').trim();
  return name && name in iconPaths ? (name as IconName) : null;
}

/** 分类图标键指向候选图标库（`custom-<id>`）时，返回可直接放进 `<img>` 的地址。 */
export function customIconUrl(key: string | null | undefined): string | null {
  const matched = /^custom-(\d+)$/.exec((key ?? '').trim());
  return matched ? appUrl(`/icon-library/${matched[1]}`) : null;
}
