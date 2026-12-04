/** 前后端共享的数据结构（与 Rust 端 serde 输出保持一一对应）。 */

export type Role = 'admin' | 'user';

export interface User {
  id: number;
  username: string;
  role: Role;
  must_change_password: boolean;
  created_at: number;
  last_login_at: number | null;
}

export interface Category {
  id: number;
  name: string;
  icon: string;
  sort_order: number;
  created_at: number;
  site_count: number;
}

export interface Site {
  id: number;
  title: string;
  url: string;
  description: string;
  icon_url: string;
  category_id: number | null;
  slug: string | null;
  sort_order: number;
  is_pinned: boolean;
  is_visible: boolean;
  click_count: number;
  created_at: number;
  updated_at: number;
  /** 技术指纹：导入/详情接口顺带探测，门户接口只返回缓存过的。 */
  tech?: TechTag[];
  /** 站点性质与运行状态：后台列表接口按站点目录实时探测。 */
  site_info?: SiteInfo;
}

/** 站点性质 / 运行方式 / 支持情况（后端 siteinfo 模块输出）。 */
export interface SiteInfo {
  /** external / missing / empty / no_entry / nested_entry / source / static_multi / spa / framework */
  kind: string;
  kind_label: string;
  /** static / spa / framework / unsupported / none */
  runtime: string;
  runtime_label: string;
  /** ok / partial / unsupported */
  support: string;
  support_label: string;
  /** 一句话说明（缺失原因、构建建议等）。 */
  detail: string;
  /** 识别到的资源包类型标识，无则为空串。 */
  pack: string;
  pack_label: string;
  entry: string | null;
  files: number;
  bytes: number;
}

/** 一条技术特征，由后端扫描站点目录得出。 */
/** 删除站点后的磁盘资源清理结果（外链站点没有落盘资源，两个 removed 均为 false）。 */
export interface SitePurgeResult {
  site_dir: string | null;
  site_dir_removed: boolean;
  zip: string | null;
  zip_removed: boolean;
  errors: string[];
}

/** `DELETE /api/sites/{id}` 的返回体。 */
export interface SiteDeleteResult {
  deleted: number;
  files: SitePurgeResult;
}

export interface TechTag {
  /** language / framework / build / database / standard / feature / kind */
  group: string;
  label: string;
  evidence: string;
}

/** 后端统一分页结构 [`onesite_core::model::Page`]。 */
export interface Page<T> {
  items: T[];
  total: number;
  page: number;
  per_page: number;
  total_pages: number;
}

export interface PortalSettings {
  site_name: string;
  site_description: string;
  icp: string;
  footer: string;
  theme: string;
  accent: string;
  logo: string;
  show_stats: boolean;
  default_view: string;
  /** 打赏：门户只在 `enabled` 为真时显示入口。 */
  donation: PortalDonation;
}

/** 门户展示用的打赏配置：图片地址指向只读接口 `/donation/qr`。 */
export interface PortalDonation {
  enabled: boolean;
  title: string;
  description: string;
  /** 只读图片地址，已带 `?v=<updated_at>`，换图后自动刷新。 */
  image_url: string;
  /** 收款码版本号：0 表示内置默认图。 */
  image_version: number;
  /** 是否为后台上传的自有图片。 */
  image_custom: boolean;
}

export interface PortalStats {
  total_sites: number;
  total_clicks: number;
  today_clicks: number;
}

export interface BootstrapPayload {
  settings: PortalSettings;
  categories: Category[];
  sites: Site[];
  stats: PortalStats;
  generated_at: number;
}

export interface SearchPayload {
  q: string;
  items: Site[];
  total: number;
}

export interface ClickPayload {
  site_id: number;
  click_count: number;
  today: number;
  today_hits: number;
}

/** `GET /api/settings`：分组视图 + 扁平视图 + 允许的分组白名单。 */
export interface SettingsPayload {
  settings: Record<string, Record<string, string>>;
  flat: Record<string, string>;
  groups: string[];
}

/** `GET /api/tokens`：已签发的外部 API 令牌（不含明文与哈希）。 */
export interface ApiToken {
  id: number;
  name: string;
  prefix: string;
  scopes: string[];
  created_at: number;
  last_used_at: number | null;
  expires_at: number | null;
  /** 令牌明文：0.1.15 起随列表返回，可直接查看复制；更早签发的令牌为 null。 */
  token: string | null;
}

/** `GET /api/storage/tree`：单层目录列举。 */
export interface StorageEntry {
  name: string;
  path: string;
  /** 服务器绝对路径：导入接口只认绝对路径，选中条目直接回填这个字段。 */
  abs_path?: string;
  kind: 'dir' | 'file';
  size: number;
  modified: number;
  is_site_root: boolean;
  child_count: number;
}

/** 后台「服务器目录」可浏览的一个根（站点目录 / 共享目录 / 飞牛授权目录）。 */
export interface StorageRoot {
  key: string;
  label: string;
  path: string;
  writable: boolean;
  source: 'settings' | 'share' | 'authorized' | string;
  exists: boolean;
}

export interface StorageTree {
  root: string;
  root_key?: string;
  root_label?: string;
  root_writable?: boolean;
  roots?: StorageRoot[];
  path: string;
  parent: string | null;
  entries: StorageEntry[];
  truncated: boolean;
  /** 当前根目录不可用（未挂载或授权已撤销）。 */
  missing?: boolean;
}

export interface StorageSummary {
  root: string;
  dirs: number;
  files: number;
  bytes: number;
  site_roots: number;
  truncated: boolean;
}

/** `GET /api/logs`：日志分页。 */
export interface LogItem {
  index: number;
  time: string;
  level: string;
  message: string;
}

export interface LogPage {
  items: LogItem[];
  total: number;
  page: number;
  per_page: number;
  total_pages: number;
  counts: Record<string, number>;
  file: string;
  size: number;
  truncated: boolean;
}

/** `GET /api/backups`：备份文件描述。 */
export interface BackupItem {
  name: string;
  kind: 'manual' | 'imported' | 'safety' | 'auto' | 'other';
  size: number;
  created_at: number;
}

export interface BackupList {
  dir: string;
  items: BackupItem[];
  total: number;
}

export interface AuditItem {
  id: number;
  actor_id: number | null;
  /** 后端 LEFT JOIN users 得到的操作者用户名；用户已删除或系统动作为 null。 */
  actor_name: string | null;
  action: string;
  target: string;
  detail: string;
  ip: string | null;
  created_at: number;
}

export interface Envelope<T> {
  ok: boolean;
  data?: T;
  error?: { code: string; message: string };
}
