/**
 * 极简路径路由：服务端对 `<前缀>/`、`<前缀>/admin`、`<前缀>/donate` 均回落 index.html，
 * 前端按 location.pathname 去掉部署前缀后判定渲染哪个视图。
 */

import { appBase, appUrl } from './appPath';

export type Route = 'portal' | 'admin' | 'donate';

/** 去掉部署前缀后的站内路径，如 `/admin`；根路径返回空串。 */
function routePath(): string {
  const base = appBase();
  const path = window.location.pathname;
  const relative = path.startsWith(base) ? path.slice(base.length) : path.replace(/^\/+/, '');
  return `/${relative}`.replace(/\/+$/, '');
}

export function currentRoute(): Route {
  const path = routePath();
  if (path === '/admin') return 'admin';
  if (path === '/donate') return 'donate';
  return 'portal';
}

export function navigate(path: string): void {
  const target = appUrl(path);
  if (window.location.pathname === target) return;
  window.history.pushState({}, '', target);
  window.dispatchEvent(new PopStateEvent('popstate'));
  window.scrollTo({ top: 0 });
}

export function onRouteChange(handler: () => void): () => void {
  window.addEventListener('popstate', handler);
  return () => window.removeEventListener('popstate', handler);
}
