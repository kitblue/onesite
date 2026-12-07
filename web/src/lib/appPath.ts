/**
 * 应用部署前缀。
 *
 * 正常部署时应用挂在站点根（`/`）；飞牛统一网关下挂在 `/app/onesite/`，
 * 浏览器地址里不再有额外端口。前缀由服务端注入到入口 HTML 的 `<base href>`，
 * 浏览器通过 `document.baseURI` 给出解析基准，因此这里只依赖它，
 * 不读 `location.pathname`——SPA 子路由（`/admin`、`/donate`）不会带偏结果。
 */

/** 应用根的绝对路径，始终以 `/` 结尾（`/` 或 `/app/onesite/`）。 */
export function appBase(): string {
  try {
    return new URL('./', document.baseURI).pathname;
  } catch {
    return '/';
  }
}

/** 站内路径补上部署前缀：`/api/sites` → `/app/onesite/api/sites`。 */
export function appUrl(path: string): string {
  return `${appBase()}${path.replace(/^\/+/, '')}`;
}
