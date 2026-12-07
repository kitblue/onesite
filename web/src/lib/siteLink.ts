/**
 * 站点链接的统一口径。
 *
 * 托管站点的地址只由 slug 决定：数据库里存站内路径（`/s/<slug>/`），
 * 换 IP、换域名或走反向代理后链接依然有效；外链站点原样返回用户填写的地址。
 */

import { appUrl } from './appPath';

interface LinkSite {
  url: string;
  slug?: string | null;
}

/** 站内可用的地址：托管站点走 `/s/<slug>/`，外链原样返回。 */
export function sitePath(site: LinkSite): string {
  return site.slug ? appUrl(`/s/${site.slug}/`) : site.url;
}

/** 复制 / 分享用的完整地址：相对路径按当前 origin 补全。 */
export function absoluteUrl(url: string): string {
  if (!url) return url;
  try {
    return new URL(url, document.baseURI).href;
  } catch {
    return url;
  }
}

/** 列表 / 卡片上的地址文案：托管站点显示站内路径，外链去掉协议。 */
export function siteAddressText(site: LinkSite): string {
  if (site.slug) return appUrl(`/s/${site.slug}/`);
  try {
    const url = new URL(site.url, window.location.href);
    const path = url.pathname.replace(/\/+$/, '') || '/';
    return `${url.host}${path === '/' ? '' : path}` || site.url;
  } catch {
    return site.url;
  }
}
