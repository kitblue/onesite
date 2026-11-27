/**
 * 主题管理：auto / light / dark 三态，localStorage 持久化，
 * 并把后台配置的品牌色注入 CSS 变量（派生 hover / soft / ring）。
 */

export type ThemeMode = 'auto' | 'light' | 'dark';
export type ColorMode = 'light' | 'dark';

const STORAGE_KEY = 'onesite.theme';
const DARK_QUERY = '(prefers-color-scheme: dark)';

let mediaQuery: MediaQueryList | null = null;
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

/** 启动时调用一次：落地当前主题并监听系统配色变化。 */
export function initTheme(): void {
  const mode = readStored();
  apply(mode);
  mediaQuery = window.matchMedia(DARK_QUERY);
  mediaQuery.addEventListener('change', () => {
    if (readStored() === 'auto') apply('auto');
  });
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
