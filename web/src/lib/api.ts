/**
 * 后端接口封装：统一解包 `{ok, data}` 信封、统一错误文案。
 */

import type {
  ApiToken,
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
  SiteDeleteResult,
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
    throw new ApiError(
      'network_error',
      '无法连接 onesite 服务：请求被中断或服务未运行。若正在上传大文件，请先确认「设置 → 站点托管 → 上传上限（MB）」不小于压缩包体积',
      0
    );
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

/** 解析上传接口的失败响应：优先用后端信封里的错误码，其次按 HTTP 状态兜底。 */
function importFailure(status: number, text: string): ApiError {
  let payload: Envelope<unknown> | null = null;
  if (text) {
    try {
      payload = JSON.parse(text) as Envelope<unknown>;
    } catch {
      payload = null;
    }
  }
  if (payload?.error) {
    return new ApiError(payload.error.code, payload.error.message, status);
  }
  if (status === 413) {
    return new ApiError(
      'upload_too_large',
      '压缩包超过服务端上传上限：可在「设置 → 站点托管 → 上传上限（MB）」调大，填 0 表示不限制；也可改用「服务器目录」方式导入',
      status
    );
  }
  if (status === 401 || status === 403) {
    return new ApiError('unauthorized', '登录状态已失效或无导入权限，请重新登录后再试', status);
  }
  if (status === 0) {
    return new ApiError(
      'network_error',
      '与服务端的连接被中断：请先确认 onesite 服务仍在运行（后台能否正常打开）。大压缩包会自动分片上传并转为后台解压，重试时只需重新提交即可',
      status
    );
  }
  return new ApiError(`http_${status}`, `上传失败（HTTP ${status}）`, status);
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

/** 导入建站时可选的表单字段，留空由服务端按包内元数据推导。 */
export interface SiteImportInput {
  title?: string;
  slug?: string;
  description?: string;
  isVisible?: boolean;
  /** 导入成功后要写入的分类（导入接口本身不收分类，由前端补写）。 */
  categoryId?: number | null;
  /** 覆盖目标站点：替换该站点的文件与内容，并沿用原地址。 */
  targetSiteId?: number | null;
}

/** 服务端解压统计：文件数、总字节、被改写的引用数、被跳过的条目。 */
export interface SiteImportReport {
  files: number;
  bytes: number;
  rewritten: number;
  skipped_count: number;
  skipped: string[];
  /** 入口文件原本所在的子目录名；已自动提升到站点根时为该子目录。 */
  entry_dir?: string | null;
  /** 站点名称识别来源：filename / title / manifest / readme / package。 */
  name_source?: string;
  /** 导入期发现的结构问题提示（源码工程未构建等），可能为空。 */
  warnings?: string[];
}

export interface SiteImportResult {
  site: Site;
  import: SiteImportReport;
  /** 压缩包归档路径（关闭 `hosting.keep_zip` 时为 null）。 */
  archive?: string | null;
  /** 服务器目录导入时复制的字节数。 */
  bytes?: number;
  /** 实际落盘位置，用于导入后告知用户文件写到了哪。 */
  paths?: { site_dir: string; archive?: string | null; source?: string };
}

/** 各数据目录的真实绝对路径。 */
export interface StoragePaths {
  /** 实际生效的数据根目录（站点与压缩包都落在这里）。 */
  data_root: string;
  /** 取值来源：settings（后台设置）/ default（打包默认）。 */
  data_root_source: 'settings' | 'default';
  /** 当前生效的数据目录表达式（支持 ${VOL} / ${APPSHARE}）。 */
  data_root_expression: string;
  /** 用户填写的原始值，空串表示沿用默认表达式。 */
  data_root_value: string;
  data_root_is_default: boolean;
  sites_dir: string;
  zips_dir: string;
  /** 数据库文件：站点元信息与后台设置都存在这里。 */
  db_file: string;
  /** 数据库类型与版本：引擎名、SQLite 版本、schema 版本、文件体积。 */
  database: {
    engine: string;
    sqlite_version: string;
    driver: string;
    schema_version: number;
    file: string;
    size_bytes: number;
  };
  /** 实际生效的备份目录。 */
  backup_dir: string;
  backup_expression: string;
  backup_value: string;
  backup_is_default: boolean;
  /** 自动识别到的存储卷（如 /vol1）。 */
  vol: string | null;
  vol_detected: boolean;
  /** 机器上探测到的所有卷。 */
  volumes: string[];
  /** 飞牛「应用设置 → 授权目录」下发的路径；空数组表示平台没有下发。 */
  authorized_dirs: { path: string; exists: boolean }[];
  /** 可用变量说明。 */
  variables: { name: string; desc: string }[];
  notes: string[];
}

/** 图标上传结果：url 可直接写进站点或设置的图标字段。 */
export interface IconUpload {
  url: string;
  name: string;
  content_type: string;
  size: number;
}

/** 站点图标候选：从站点托管目录里识别出的自带图标，index 用于预览与选用。 */
export interface SiteIconCandidate {
  index: number;
  /** 来源说明，例如 manifest 里的路径或 favicon.ico。 */
  label: string;
  size: number;
  /** 预览地址，直接当作 img 的 src 用（需登录态）。 */
  url: string;
}

export interface SiteIconCandidates {
  site_id: number;
  count: number;
  candidates: SiteIconCandidate[];
}

/** 站点元信息重识别的建议值：来自托管目录的 title / meta / README 与分类推断。 */
export interface SiteRecognizeSuggestion {
  title: string;
  description: string;
  /** 标题来源，如 title / manifest / readme / package。 */
  name_source: string;
  entry_dir: string;
  category_id: number | null;
  category_name: string | null;
  category_score: number;
}

export interface SiteRecognizeResult {
  /** 本次实际写回的字段，如 title / description / category；空数组表示没有变化。 */
  applied: string[];
  suggestion: SiteRecognizeSuggestion;
  site: Site;
}

/** 分片上传会话：后端返回的分片大小与上限。 */
export interface UploadTicket {
  upload_id: string;
  chunk_size: number;
  max_chunks: number;
  data_root?: string;
}

export interface CategoryInput {
  name: string;
  icon?: string;
  sort_order?: number;
}

/* ------------------------------ 分片上传实现 ------------------------------ */

/**
 * 超过该体积的压缩包改走分片上传。
 *
 * 大包一次性 POST 一方面会顶到反向代理/服务端的请求体上限，另一方面单连接
 * 传几分钟极易被中间设备掐断，前端只能看到「上传连接中断」。分片后每次只传
 * 一块，断了也只重传那一块。
 */
const CHUNKED_UPLOAD_THRESHOLD = 8 * 1024 * 1024;

/** 分片上传期间可用于上报的进度回调。 */
export interface UploadOptions {
  onProgress?: (percent: number) => void;
  signal?: AbortSignal;
}

/** PUT 单个分片，返回本次传输的完成度（0~1）。 */
function putChunk(
  uploadId: string,
  index: number,
  chunk: Blob,
  bytesBefore: number,
  totalBytes: number,
  options: UploadOptions
): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open('PUT', `/api/sites/import/${uploadId}/${index}`);
    xhr.withCredentials = true;
    xhr.setRequestHeader('Accept', 'application/json');
    xhr.setRequestHeader('Content-Type', 'application/octet-stream');
    for (const [name, value] of Object.entries(csrfHeaders())) {
      xhr.setRequestHeader(name, value);
    }
    xhr.upload.onprogress = (event) => {
      if (!options.onProgress || totalBytes <= 0) return;
      const loaded = bytesBefore + (event.lengthComputable ? event.loaded : chunk.size);
      options.onProgress(Math.min(100, Math.round((loaded / totalBytes) * 100)));
    };
    xhr.onabort = () => reject(new ApiError('aborted', '已取消上传', 0));
    xhr.onerror = () =>
      reject(
        new ApiError(
          'network_error',
          `第 ${index + 1} 个分片传输中断：请确认 onesite 服务仍在运行，稍后重试即可（已上传分片会重新开始）`,
          0
        )
      );
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        resolve();
        return;
      }
      reject(importFailure(xhr.status, xhr.responseText));
    };
    if (options.signal?.aborted) {
      reject(new ApiError('aborted', '已取消上传', 0));
      return;
    }
    options.signal?.addEventListener('abort', () => xhr.abort(), { once: true });
    xhr.send(chunk);
  });
}

interface ImportJobTicket {
  job_id: string;
  status: string;
}

interface ImportJobPayload {
  job_id: string;
  status: 'running' | 'done' | 'failed';
  result?: SiteImportResult;
  error?: { code: string; message: string };
}

/** 后台导入作业的轮询间隔与最长等待时间。 */
const IMPORT_JOB_POLL_MS = 1000;
const IMPORT_JOB_TIMEOUT_MS = 60 * 60 * 1000;

/** 轮询 `/api/sites/import/jobs/{job_id}` 直到解压建站完成。 */
async function waitImportJob(jobId: string, options: UploadOptions): Promise<SiteImportResult> {
  const deadline = Date.now() + IMPORT_JOB_TIMEOUT_MS;
  for (;;) {
    if (options.signal?.aborted) throw new ApiError('aborted', '已取消上传', 0);
    const job = await send<ImportJobPayload>(`/api/sites/import/jobs/${jobId}`, 'GET');
    if (job.status === 'done' && job.result) return job.result;
    if (job.status === 'failed') {
      throw new ApiError(
        job.error?.code ?? 'import_failed',
        job.error?.message ?? '服务端解压失败，请重试',
        400
      );
    }
    if (Date.now() > deadline) {
      throw new ApiError(
        'import_timeout',
        '服务端解压时间过长，请到「站点」页确认是否已导入，或稍后重试',
        0
      );
    }
    await new Promise((resolve) => setTimeout(resolve, IMPORT_JOB_POLL_MS));
  }
}

/** 大压缩包：init → 逐片 PUT → complete，失败时回滚服务端临时目录。 */
async function uploadSiteZipInChunks(
  file: File,
  input: SiteImportInput,
  options: UploadOptions
): Promise<SiteImportResult> {
  const ticket = await send<UploadTicket>('/api/sites/import/init', 'POST', {
    file_name: file.name,
    total_bytes: file.size
  });
  const chunkSize = ticket.chunk_size > 0 ? ticket.chunk_size : CHUNKED_UPLOAD_THRESHOLD / 2;
  const total = Math.max(1, Math.ceil(file.size / chunkSize));
  try {
    for (let index = 0; index < total; index += 1) {
      if (options.signal?.aborted) throw new ApiError('aborted', '已取消上传', 0);
      const start = index * chunkSize;
      const chunk = file.slice(start, Math.min(file.size, start + chunkSize));
      await putChunk(ticket.upload_id, index, chunk, start, file.size, options);
    }
    options.onProgress?.(100);
    const started = await send<ImportJobTicket>(
      `/api/sites/import/${ticket.upload_id}/complete`,
      'POST',
      {
        title: input.title?.trim() ?? '',
        slug: input.slug?.trim() ?? '',
        description: input.description?.trim() ?? '',
        is_visible: input.isVisible !== false,
        target_site_id: input.targetSiteId ?? null
      }
    );
    // 解压与建站在服务端后台执行，避免大包解压期间连接被反代掐断。
    return await waitImportJob(started.job_id, options);
  } catch (err) {
    // 失败后立刻回收临时分片，避免在大包场景下把数据盘塞满。
    void fetch(`/api/sites/import/${ticket.upload_id}`, {
      method: 'DELETE',
      credentials: 'same-origin',
      headers: csrfHeaders()
    }).catch(() => undefined);
    throw err;
  }
}

/** multipart 上传的公共封装：统一拼 CSRF 头、解析信封并抛 ApiError。 */
async function uploadMultipart<T>(
  path: string,
  file: File | Blob,
  fileName: string,
  failure: string
): Promise<T> {
  const body = new FormData();
  body.append('file', file, fileName);
  let response: Response;
  try {
    response = await fetch(path, {
      method: 'POST',
      credentials: 'same-origin',
      headers: { Accept: 'application/json', ...csrfHeaders() },
      body
    });
  } catch {
    throw new ApiError('network_error', `无法连接 onesite 服务：${failure}`, 0);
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
    throw new ApiError(
      payload?.error?.code ?? `http_${response.status}`,
      payload?.error?.message ?? `${failure}（HTTP ${response.status}）`,
      response.status
    );
  }
  return payload.data as T;
}

/** 分类图标候选：存在数据库里的自有图标。 */
export interface IconLibraryItem {
  id: number;
  /** 图标键：分类字段里就存这个值（`custom-<id>`）。 */
  name: string;
  /** 可直接放进 `<img src>` 的地址。 */
  url: string;
  content_type: string;
  size: number;
}

/** 打赏收款码：图片存在数据库里，`custom` 为假表示当前用的是内置默认图。 */
export interface DonationQr {
  custom: boolean;
  content_type: string;
  size: number;
  /** 最后更新时间，为 0 表示默认图；已拼进 `url` 的 `?v=` 参数。 */
  updated_at: number;
  /** 可直接放进 `<img src>` 的只读地址（`/donation/qr?v=...`）。 */
  url: string;
  /** 上传接口返回的单张大小上限（KB）。 */
  max_kb?: number;
}

/** `GET /api/healthz` 的返回结构（该接口直接返回 JSON，不套 `{ok, data}` 信封）。 */
export interface HealthPayload {
  ok: boolean;
  version: string;
  name: string;
  schema_version?: number;
  sessions_active?: number;
  uptime_secs?: number;
}

export const api = {
  /** 读取后端版本号，供后台界面展示，避免前端硬编码版本。 */
  async healthz(): Promise<HealthPayload> {
    const response = await fetch('/api/healthz', {
      credentials: 'same-origin',
      headers: { Accept: 'application/json' }
    });
    if (!response.ok) {
      throw new ApiError(`http_${response.status}`, '无法读取后端版本号', response.status);
    }
    return (await response.json()) as HealthPayload;
  },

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

  /** 删除站点：返回站点记录与磁盘资源的清理结果（站点目录、归档 zip）。 */
  deleteSite(id: number): Promise<SiteDeleteResult> {
    return send<SiteDeleteResult>(`/api/sites/${id}`, 'DELETE');
  },

  /** 站点详情：返回单站点并附带技术指纹；refresh=true 时忽略后端缓存强制重扫。 */
  detailSite(id: number, refresh = false): Promise<Site> {
    return request<Site>(`/api/sites/${id}${refresh ? '?refresh=1' : ''}`);
  },

  setSiteVisibility(id: number, visible: boolean): Promise<unknown> {
    return send<unknown>(`/api/sites/${id}/visibility`, 'POST', { visible });
  },

  /** 站点图标候选：从托管目录识别站点自带图标（manifest / <link rel=icon> / favicon 等）。 */
  listSiteIconCandidates(id: number): Promise<SiteIconCandidates> {
    return request<SiteIconCandidates>(`/api/sites/${id}/icon-candidates`);
  },

  /** 选用候选图标：后端复制进 icons/ 并返回可直接写入 icon_url 的地址。 */
  applySiteIconCandidate(id: number, index: number): Promise<{ url: string; label: string }> {
    return send<{ url: string; label: string }>(
      `/api/sites/${id}/icon-candidates/${index}`,
      'POST',
      {}
    );
  },

  reorderSites(ids: number[]): Promise<unknown> {
    return send<unknown>('/api/sites/reorder', 'POST', { ids });
  },

  /**
   * 重新识别站点元信息：从托管目录读 `<title>`、manifest、README、package.json，
   * 顺带用主题词库推断分类。默认不覆盖已有分类，避免把人工整理的结果冲掉。
   */
  recognizeSite(id: number, overwriteCategory = false): Promise<SiteRecognizeResult> {
    return send<SiteRecognizeResult>(`/api/sites/${id}/recognize`, 'POST', {
      apply: true,
      overwrite_category: overwriteCategory
    });
  },

  /**
   * 上传 zip 包建站：小包走 multipart 单请求，大包走分片上传。
   * 用 XHR 而非 fetch 以拿到上传进度（fetch 无法观测请求体进度）。
   */
  importSiteZip(
    file: File,
    input: SiteImportInput = {},
    options: UploadOptions = {}
  ): Promise<SiteImportResult> {
    if (file.size > CHUNKED_UPLOAD_THRESHOLD) {
      return uploadSiteZipInChunks(file, input, options);
    }
    const body = new FormData();
    body.append('file', file, file.name);
    const title = input.title?.trim();
    if (title) body.append('title', title);
    const slug = input.slug?.trim();
    if (slug) body.append('slug', slug);
    const description = input.description?.trim();
    if (description) body.append('description', description);
    body.append('is_visible', input.isVisible === false ? '0' : '1');
    if (input.targetSiteId != null) {
      body.append('target_site_id', String(input.targetSiteId));
    }

    return new Promise<SiteImportResult>((resolve, reject) => {
      const xhr = new XMLHttpRequest();
      xhr.open('POST', '/api/sites/import');
      xhr.withCredentials = true;
      xhr.setRequestHeader('Accept', 'application/json');
      for (const [name, value] of Object.entries(csrfHeaders())) {
        xhr.setRequestHeader(name, value);
      }

      xhr.upload.onprogress = (event) => {
        if (!event.lengthComputable || event.total <= 0) return;
        options.onProgress?.(Math.min(100, Math.round((event.loaded / event.total) * 100)));
      };
      xhr.onabort = () => reject(new ApiError('aborted', '已取消上传', 0));
      xhr.onerror = () =>
        reject(
          new ApiError(
            'network_error',
            '上传连接中断：请确认 onesite 服务仍在运行后重试。超过 8 MB 的压缩包会分片上传，中断只需重传失败的分片',
            0
          )
        );
      xhr.ontimeout = () => reject(new ApiError('network_error', '上传超时，请稍后重试', 0));
      xhr.onload = () => {
        let payload: Envelope<SiteImportResult | ImportJobTicket> | null = null;
        try {
          payload = xhr.responseText
            ? (JSON.parse(xhr.responseText) as Envelope<SiteImportResult | ImportJobTicket>)
            : null;
        } catch {
          payload = null;
        }
        if (xhr.status >= 200 && xhr.status < 300 && payload?.ok === true && payload.data) {
          const data = payload.data;
          // 服务端受理上传后把解压建站转到后台，这里改用轮询取结果，
          // 避免解压耗时超过反向代理读超时导致连接被掐断。
          if ('job_id' in data) {
            // 请求体已全部送达，剩余进度只剩服务端解压。
            options.onProgress?.(100);
            waitImportJob(data.job_id, options).then(resolve).catch(reject);
            return;
          }
          resolve(data);
          return;
        }
        reject(importFailure(xhr.status, xhr.responseText));
      };

      if (options.signal) {
        if (options.signal.aborted) {
          reject(new ApiError('aborted', '已取消上传', 0));
          return;
        }
        options.signal.addEventListener('abort', () => xhr.abort(), { once: true });
      }
      xhr.send(body);
    });
  },

  /** 站点新建后按需补写分类（导入接口本身不接受分类字段）。 */
  assignSiteCategory(site: Site, categoryId: number | null): Promise<Site> {
    return send<Site>(`/api/sites/${site.id}`, 'PUT', {
      title: site.title,
      url: site.url,
      description: site.description ?? '',
      icon_url: site.icon_url ?? '',
      category_id: categoryId,
      slug: site.slug || null,
      sort_order: site.sort_order,
      is_pinned: site.is_pinned,
      is_visible: site.is_visible
    });
  },

  /** 上传图标（multipart）：本地上传与粘贴图片共用，返回可写进 icon_url 的地址。 */
  async uploadIcon(file: File | Blob, fileName = 'icon.png'): Promise<IconUpload> {
    return await uploadMultipart<IconUpload>('/api/icons', file, fileName, '图标上传失败');
  },

  /* ------------------------------ 分类图标候选 ------------------------------ */

  /** 候选图标清单：存在数据库里，数据目录不会多出图片文件。 */
  listIconLibrary(): Promise<{ items: IconLibraryItem[] }> {
    return request<{ items: IconLibraryItem[] }>('/api/icon-library');
  },

  /** 上传一张新的候选图标，返回的 `name` 即分类图标键（`custom-<id>`）。 */
  async uploadIconLibrary(file: File | Blob, fileName = 'icon.png'): Promise<IconLibraryItem> {
    return await uploadMultipart<IconLibraryItem>('/api/icon-library', file, fileName, '候选图标上传失败');
  },

  deleteIconLibrary(id: number): Promise<{ deleted: number; name: string }> {
    return send<{ deleted: number; name: string }>(`/api/icon-library/${id}`, 'DELETE');
  },

  /* -------------------------------- 打赏收款码 -------------------------------- */

  /** 收款码元信息：是否自有图片、类型、大小与可直接引用的地址。 */
  getDonationQr(): Promise<DonationQr> {
    return request<DonationQr>('/api/donation');
  },

  /** 上传或更换收款码：图片直接存进数据库文件，不落盘。 */
  async uploadDonationQr(file: File | Blob, fileName = 'donate.png'): Promise<DonationQr> {
    return await uploadMultipart<DonationQr>('/api/donation/qr', file, fileName, '收款码上传失败');
  },

  /** 清除自有收款码，回到内置默认图。 */
  clearDonationQr(): Promise<DonationQr> {
    return send<DonationQr>('/api/donation/qr', 'DELETE');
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

  /** 修改内置管理员密码：后台只保留唯一账号 admin，不提供新建用户接口。 */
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

  /* -------------------------------- API 令牌 -------------------------------- */

  listTokens(): Promise<{ items: ApiToken[]; total: number }> {
    return request<{ items: ApiToken[]; total: number }>('/api/tokens');
  },

  /** 签发令牌：响应里的 `token` 明文只出现这一次。 */
  createToken(input: {
    name: string;
    scopes?: string[];
    expires_in_days?: number;
  }): Promise<{ id: number; token: string; prefix: string; scopes: string[]; expires_at: number | null }> {
    return send<{ id: number; token: string; prefix: string; scopes: string[]; expires_at: number | null }>(
      '/api/tokens',
      'POST',
      input
    );
  },

  revokeToken(id: number): Promise<{ id: number }> {
    return send<{ id: number }>(`/api/tokens/${id}`, 'DELETE');
  },

  /* ------------------------------- 数据目录 -------------------------------- */

  storageTree(path = '', root = ''): Promise<StorageTree> {
    return request<StorageTree>(`/api/storage/tree${toQuery({ path, root })}`);
  },

  storageSummary(): Promise<StorageSummary> {
    return request<StorageSummary>('/api/storage/summary');
  },

  /** 各数据目录的真实绝对路径与用途说明。 */
  storagePaths(): Promise<StoragePaths> {
    return request<StoragePaths>('/api/storage/paths');
  },

  /** 从服务器上的目录或 zip 直读建站：目录直接复制，zip 解压入库，源文件保持原样。 */
  async importSitePath(path: string, input: SiteImportInput = {}): Promise<SiteImportResult> {
    const started = await send<ImportJobTicket>('/api/sites/import-path', 'POST', {
      path,
      title: input.title?.trim() || null,
      slug: input.slug?.trim() || null,
      description: input.description?.trim() || null,
      is_visible: input.isVisible !== false,
      target_site_id: input.targetSiteId ?? null
    });
    // 目录复制与建站同样在服务端后台执行，轮询作业拿结果。
    return await waitImportJob(started.job_id, {});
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
