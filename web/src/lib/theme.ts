/**
 * 主题管理：auto / light / dark 三态，localStorage 持久化，
 * 并把后台配置的品牌色注入 CSS 变量（派生 hover / soft / ring）。
 */

export type ThemeMode = 'auto' | 'light' | 'dark';
export type ColorMode = 'light' | 'dark';

const STORAGE_KEY = 'onesite.theme';
const DARK_QUERY = '(prefers-color-scheme: dark)';

const listeners = new Set<(mode: ThemeMode, color: ColorMode) => void>();

function readStored(): ThemeMode {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw === 'light' || raw === 'dark' || raw === 'auto') return raw;
  } catch {
    /* 隐私模式 / 禁用存储时静默降级 */
  }
  return 'auto';
}

export function resolveColor(mode: ThemeMode): ColorMode {
  if (mode !== 'auto') return mode;
  return window.matchMedia(DARK_QUERY).matches ? 'dark' : 'light';
}

function apply(mode: ThemeMode): ColorMode {
  const color = resolveColor(mode);
  const root = document.documentElement;
  root.dataset.theme = mode;
  root.dataset.colorMode = color;
  for (const listener of listeners) listener(mode, color);
  return color;
}

export function getThemeMode(): ThemeMode {
  return readStored();
}

export function setThemeMode(mode: ThemeMode): void {
  try {
    if (mode === 'auto') localStorage.removeItem(STORAGE_KEY);
    else localStorage.setItem(STORAGE_KEY, mode);
  } catch {
    /* 忽略存储失败，主题仍在本次会话生效 */
  }
  apply(mode);
}

export function toggleTheme(): ThemeMode {
  const current = resolveColor(readStored());
  const next: ThemeMode = current === 'dark' ? 'light' : 'dark';
  setThemeMode(next);
  return next;
}

export function onThemeChange(handler: (mode: ThemeMode, color: ColorMode) => void): () => void {
  listeners.add(handler);
  return () => listeners.delete(handler);
}

/** 把后台配置的主色写进 CSS 变量；非法值直接忽略。 */
export function applyAccent(accent: string): void {
  const value = accent.trim();
  if (!/^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(value)) return;
  const root = document.documentElement.style;
  root.setProperty('--accent-500', value);
  root.setProperty('--accent-600', `color-mix(in srgb, ${value} 84%, #000)`);
  root.setProperty('--accent-700', `color-mix(in srgb, ${value} 68%, #000)`);
  root.setProperty('--accent-soft', `color-mix(in srgb, ${value} 14%, transparent)`);
  root.setProperty('--accent-ring', `color-mix(in srgb, ${value} 45%, transparent)`);
}

/** 后台设置里的主题主色预设，value 写入 appearance.accent，label 仅作展示。 */
export interface AccentPreset {
  label: string;
  value: string;
}

export const ACCENT_PRESETS: AccentPreset[] = [
  { label: '经典蓝', value: '#3b82f6' },
  { label: '靛青紫', value: '#6366f1' },
  { label: '湖水青', value: '#14b8a6' },
  { label: '松林绿', value: '#22c55e' },
  { label: '琥珀橙', value: '#f59e0b' },
  { label: '玫瑰红', value: '#f43f5e' },
  { label: '紫罗兰', value: '#a855f7' },
  { label: '石墨灰', value: '#64748b' }
];
