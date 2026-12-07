/**
 * 极简路径路由：服务端对 /、/admin、/donate 均回落 index.html，
 * 前端按 location.pathname 判定渲染哪个视图。
 */

export type Route = 'portal' | 'admin' | 'donate';

export function currentRoute(): Route {
  const path = window.location.pathname.replace(/\/+$/, '');
  if (path === '/admin') return 'admin';
  if (path === '/donate') return 'donate';
  return 'portal';
}

export function navigate(path: string): void {
  if (window.location.pathname === path) return;
  window.history.pushState({}, '', path);
  window.dispatchEvent(new PopStateEvent('popstate'));
  window.scrollTo({ top: 0 });
}

export function onRouteChange(handler: () => void): () => void {
  window.addEventListener('popstate', handler);
  return () => window.removeEventListener('popstate', handler);
}
