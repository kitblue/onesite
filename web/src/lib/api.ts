/**
 * 后端接口封装：统一解包 `{ok, data}` 信封、统一错误文案。
 */

import type {
  AuditItem,
  BackupItem,
  BackupList,
  BootstrapPayload,
  Category,
  ClickPayload,
  Envelope,
  LogPage,
  Page,
  SearchPayload,
  SettingsPayload,
  Site,
  StorageSummary,
  StorageTree,
  User
} from './types';

export class ApiError extends Error {
  readonly code: string;
  readonly status: number;

  constructor(code: string, message: string, status: number) {
    super(message);
    this.name = 'ApiError';
    this.code = code;
    this.status = status;
  }
}

/** 登录响应里顺带下发的 CSRF 令牌，内存中留一份兜底。 */
let csrfFromLogin = '';

/**
 * 读取 CSRF 令牌：优先用登录响应下发值，其次读双提交 Cookie
 * （Cookie 名为「会话 Cookie 名 + _csrf」，刻意不加 HttpOnly 以便前端读取）。
 */
export function readCsrfToken(): string {
  if (csrfFromLogin) return csrfFromLogin;
  const cookies = document.cookie ? document.cookie.split(';') : [];
  for (const raw of cookies) {
    const [name, ...rest] = raw.trim().split('=');
    if (name && name.endsWith('_csrf')) {
      return decodeURIComponent(rest.join('='));
    }
  }
  return '';
}

function csrfHeaders(): Record<string, string> {
  const token = readCsrfToken();
  return token ? { 'X-CSRF-Token': token } : {};
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      credentials: 'same-origin',
      ...init,
      headers: {
        Accept: 'application/json',
        ...(init?.body ? { 'Content-Type': 'application/json' } : {}),
        ...(init?.headers ?? {})
      }
    });
  } catch {
    throw new ApiError('network_error', '网络异常，请检查服务是否在运行', 0);
  }

  const text = await response.text();
  let payload: Envelope<T> | null = null;
  if (text) {
    try {
      payload = JSON.parse(text) as Envelope<T>;
    } catch {
      payload = null;
    }
  }

  if (!response.ok || !payload || payload.ok !== true) {
    const code = payload?.error?.code ?? `http_${response.status}`;
    const message = payload?.error?.message ?? `请求失败（HTTP ${response.status}）`;
    throw new ApiError(code, message, response.status);
  }

  return payload.data as T;
}

/** 写操作统一入口：自动携带 CSRF 令牌与 JSON 请求体。 */
function send<T>(path: string, method: string, body?: unknown): Promise<T> {
  return request<T>(path, {
    method,
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    headers: csrfHeaders()
  });
}

function toQuery(params: Record<string, string | number | boolean | null | undefined>): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === null || value === '') continue;
    search.set(key, String(value));
  }
  const text = search.toString();
  return text ? `?${text}` : '';
}

export interface SiteQuery {
  page?: number;
  per_page?: number;
  keyword?: string;
  category_id?: number | null;
  visible?: boolean | null;
}

export interface SiteInput {
  title: string;
  url: string;
  description?: string;
  icon_url?: string;
  category_id?: number | null;
  slug?: string | null;
  sort_order?: number;
  is_pinned?: boolean;
  is_visible?: boolean;
}

export interface CategoryInput {
  name: string;
  icon?: string;
  sort_order?: number;
}

export const api = {
  bootstrap(): Promise<BootstrapPayload> {
    return request<BootstrapPayload>('/api/portal/bootstrap');
  },

  search(keyword: string, signal?: AbortSignal): Promise<SearchPayload> {
    const query = new URLSearchParams({ q: keyword });
    return request<SearchPayload>(`/api/portal/search?${query.toString()}`, { signal });
  },

  click(siteId: number): Promise<ClickPayload> {
    return send<ClickPayload>(`/api/portal/click/${siteId}`, 'POST');
  },

  me(): Promise<{ user: User }> {
    return request<{ user: User }>('/api/auth/me');
  },

  /* ---------------------------------- 站点 ---------------------------------- */

  listSites(query: SiteQuery = {}): Promise<Page<Site>> {
    return request<Page<Site>>(`/api/sites${toQuery({ ...query })}`);
  },

  createSite(input: SiteInput): Promise<Site> {
    return send<Site>('/api/sites', 'POST', input);
  },

  updateSite(id: number, input: SiteInput): Promise<Site> {
    return send<Site>(`/api/sites/${id}`, 'PUT', input);
  },

  deleteSite(id: number): Promise<unknown> {
    return send<unknown>(`/api/sites/${id}`, 'DELETE');
  },

  setSiteVisibility(id: number, visible: boolean): Promise<unknown> {
    return send<unknown>(`/api/sites/${id}/visibility`, 'POST', { visible });
  },

  reorderSites(ids: number[]): Promise<unknown> {
    return send<unknown>('/api/sites/reorder', 'POST', { ids });
  },

  /* ---------------------------------- 分类 ---------------------------------- */

  listCategories(): Promise<{ items: Category[]; total: number }> {
    return request<{ items: Category[]; total: number }>('/api/categories');
  },

  createCategory(input: CategoryInput): Promise<Category> {
    return send<Category>('/api/categories', 'POST', input);
  },

  updateCategory(id: number, input: Partial<CategoryInput>): Promise<Category> {
    return send<Category>(`/api/categories/${id}`, 'PATCH', input);
  },

  deleteCategory(id: number): Promise<unknown> {
    return send<unknown>(`/api/categories/${id}`, 'DELETE');
  },

  reorderCategories(ids: number[]): Promise<unknown> {
    return send<unknown>('/api/categories/reorder', 'POST', { ids });
  },

  /* ---------------------------------- 设置 ---------------------------------- */

  getSettings(): Promise<SettingsPayload> {
    return request<SettingsPayload>('/api/settings');
  },

  putSettings(
    patch: Record<string, string>
  ): Promise<{ updated: number; keys: string[]; settings: SettingsPayload['settings'] }> {
    return send<{ updated: number; keys: string[]; settings: SettingsPayload['settings'] }>(
      '/api/settings',
      'PUT',
      patch
    );
  },

  /* ---------------------------------- 用户 ---------------------------------- */

  listUsers(): Promise<{ items: User[]; total: number }> {
    return request<{ items: User[]; total: number }>('/api/users');
  },

  createUser(input: { username: string; password: string; role?: string }): Promise<{ user: User }> {
    return send<{ user: User }>('/api/users', 'POST', input);
  },

  resetUserPassword(
    id: number,
    password: string,
    mustChangePassword = true
  ): Promise<{ user: User }> {
    return send<{ user: User }>(`/api/users/${id}/reset-password`, 'POST', {
      password,
      must_change_password: mustChangePassword
    });
  },

  /* ------------------------------- 数据目录 -------------------------------- */

  storageTree(path = ''): Promise<StorageTree> {
    return request<StorageTree>(`/api/storage/tree${toQuery({ path })}`);
  },

  storageSummary(): Promise<StorageSummary> {
    return request<StorageSummary>('/api/storage/summary');
  },

  /* ---------------------------------- 日志 ---------------------------------- */

  listLogs(params: {
    level?: string;
    keyword?: string;
    page?: number;
    per_page?: number;
  } = {}): Promise<LogPage> {
    return request<LogPage>(`/api/logs${toQuery({ ...params })}`);
  },

  /* ---------------------------------- 备份 ---------------------------------- */

  listBackups(): Promise<BackupList> {
    return request<BackupList>('/api/backups');
  },

  createBackup(note?: string): Promise<{ backup: BackupItem; dir: string }> {
    return send<{ backup: BackupItem; dir: string }>('/api/backups', 'POST', {
      note: note ?? null
    });
  },

  restoreBackup(
    name: string
  ): Promise<{ restored: string; schema_version: number; safety_backup?: string }> {
    return send<{ restored: string; schema_version: number; safety_backup?: string }>(
      `/api/backups/${encodeURIComponent(name)}/restore`,
      'POST'
    );
  },

  backupDownloadUrl(name: string): string {
    return `/api/backups/${encodeURIComponent(name)}`;
  },

  /** 上传本地备份文件（原始字节流，服务端按 Bytes 接收）。 */
  async importBackup(file: File, name?: string): Promise<{ backup: BackupItem }> {
    const response = await fetch(`/api/backups/import${toQuery({ name })}`, {
      method: 'POST',
      credentials: 'same-origin',
      headers: {
        Accept: 'application/json',
        'Content-Type': 'application/octet-stream',
        ...csrfHeaders()
      },
      body: await file.arrayBuffer()
    });
    const text = await response.text();
    const payload = text ? (JSON.parse(text) as Envelope<{ backup: BackupItem }>) : null;
    if (!response.ok || !payload || payload.ok !== true) {
      throw new ApiError(
        payload?.error?.code ?? `http_${response.status}`,
        payload?.error?.message ?? `导入失败（HTTP ${response.status}）`,
        response.status
      );
    }
    return payload.data as { backup: BackupItem };
  },

  /* ---------------------------------- 审计 ---------------------------------- */

  listAudit(params: { page?: number; per_page?: number } = {}): Promise<Page<AuditItem>> {
    return request<Page<AuditItem>>(`/api/audit${toQuery({ ...params })}`);
  },

  /* ---------------------------------- 鉴权 ---------------------------------- */

  async login(
    username: string,
    password: string
  ): Promise<{ user: User; csrf_token: string }> {
    const data = await request<{ user: User; expires_at: number; csrf_token: string }>(
      '/api/auth/login',
      { method: 'POST', body: JSON.stringify({ username, password }) }
    );
    csrfFromLogin = data.csrf_token ?? '';
    return { user: data.user, csrf_token: data.csrf_token };
  },

  async logout(): Promise<void> {
    await send<unknown>('/api/auth/logout', 'POST');
    csrfFromLogin = '';
  }
};
