/**
 * 写剪贴板的小工具。
 *
 * 后台常用局域网 http 地址访问（例如 `http://192.168.31.112:8790`），
 * 这类非安全上下文里浏览器不提供 `navigator.clipboard`，直接调用会静默失败，
 * 表现为「复制按钮点了没反应」。这里优先用 Clipboard API，不可用时退回
 * 隐藏 textarea + `document.execCommand('copy')` 的旧办法。
 */
export async function copyText(value: string): Promise<boolean> {
  if (!value) return false;
  try {
    if (window.isSecureContext && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(value);
      return true;
    }
  } catch {
    /* 授权被拒或调用失败时继续走兜底 */
  }
  const area = document.createElement('textarea');
  area.value = value;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.top = '-1000px';
  area.style.opacity = '0';
  document.body.appendChild(area);
  try {
    area.select();
    area.setSelectionRange(0, value.length);
    return document.execCommand('copy');
  } catch {
    return false;
  } finally {
    document.body.removeChild(area);
  }
}
