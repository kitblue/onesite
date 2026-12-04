/** 后台视图标识、分组与导航元数据（侧栏分组的唯一来源）。 */
import type { IconName } from '$lib/icons';

export type AdminTab =
  | 'overview'
  | 'sites'
  | 'categories'
  | 'users'
  | 'tokens'
  | 'storage'
  | 'logs'
  | 'backups'
  | 'settings';

/** 专业工作台语义下的侧栏分组。 */
export type AdminGroup = 'workbench' | 'content' | 'identity' | 'system';

/** 分组展示顺序，同时决定 ADMIN_GROUPS 的排列。 */
export const GROUP_ORDER: AdminGroup[] = ['workbench', 'content', 'identity', 'system'];

export const GROUP_LABELS: Record<AdminGroup, string> = {
  workbench: '工作台',
  content: '内容',
  identity: '身份与配置',
  system: '系统运维'
};

export interface TabMeta {
  key: AdminTab;
  label: string;
  icon: IconName;
  desc: string;
  group: AdminGroup;
  groupLabel: string;
  /** 组内展示顺序，从 1 开始。 */
  order: number;
  /** 供侧栏搜索匹配的补充词。 */
  keywords?: string[];
}

export interface AdminGroupMeta {
  group: AdminGroup;
  label: string;
  items: TabMeta[];
}

export const ADMIN_TABS: TabMeta[] = [
  {
    key: 'overview',
    label: '概览',
    icon: 'home',
    desc: '关键指标与最近操作',
    group: 'workbench',
    groupLabel: GROUP_LABELS.workbench,
    order: 1,
    keywords: ['工作台', '首页', '仪表盘', '指标', '统计', 'dashboard']
  },
  {
    key: 'sites',
    label: '站点',
    icon: 'globe',
    desc: '站点增删改与排序',
    group: 'content',
    groupLabel: GROUP_LABELS.content,
    order: 1,
    keywords: ['站点', '链接', '导航', '建站', 'zip', '上传']
  },
  {
    key: 'categories',
    label: '分类',
    icon: 'grid',
    desc: '分类维护、计数与排序',
    group: 'content',
    groupLabel: GROUP_LABELS.content,
    order: 2,
    keywords: ['分类', '分组', '目录', '标签', '排序']
  },
  {
    key: 'users',
    label: '管理员',
    icon: 'user',
    desc: '修改内置管理员 admin 的口令',
    group: 'identity',
    groupLabel: GROUP_LABELS.identity,
    order: 1,
    keywords: ['管理员', 'admin', '账号', '口令', '登录', '修改密码']
  },
  {
    key: 'tokens',
    label: 'API 令牌',
    icon: 'sparkles',
    desc: '给 AI 辅助工具签发的长期凭据',
    group: 'identity',
    groupLabel: GROUP_LABELS.identity,
    order: 3,
    keywords: ['api', 'token', '令牌', '密钥', 'ai', '助手', '自动化', 'bearer', '接口']
  },
  {
    key: 'settings',
    label: '设置',
    icon: 'sliders',
    desc: '门户与托管配置',
    group: 'identity',
    groupLabel: GROUP_LABELS.identity,
    order: 2,
    keywords: ['设置', '配置', '门户', '品牌', '站点名称', '主题色', '偏好']
  },
  {
    key: 'storage',
    label: '数据目录',
    icon: 'folder',
    desc: '托管目录浏览与站点根识别',
    group: 'system',
    groupLabel: GROUP_LABELS.system,
    order: 1,
    keywords: ['数据目录', '存储', '文件', '托管', '路径', '目录', '备份', '备份目录', '导入上限']
  },
  {
    key: 'logs',
    label: '日志',
    icon: 'terminal',
    desc: '运行日志检索与级别筛选',
    group: 'system',
    groupLabel: GROUP_LABELS.system,
    order: 2,
    keywords: ['日志', '错误', '级别', '检索', 'error', 'warn', 'info']
  },
  {
    key: 'backups',
    label: '备份',
    icon: 'shield',
    desc: '导出、导入与恢复',
    group: 'system',
    groupLabel: GROUP_LABELS.system,
    order: 3,
    keywords: ['备份', '导出', '导入', '恢复', '快照', 'snapshot']
  }
];

/** 按分组顺序、组内 order 排序后的侧栏数据。 */
export const ADMIN_GROUPS: AdminGroupMeta[] = GROUP_ORDER.map((group) => ({
  group,
  label: GROUP_LABELS[group],
  items: ADMIN_TABS.filter((item) => item.group === group).sort((a, b) => a.order - b.order)
})).filter((group) => group.items.length > 0);

/** 侧栏搜索：按 label / desc / keywords（含 key 与分组名）过滤，并丢弃空分组。 */
export function filteredAdminGroups(query: string): AdminGroupMeta[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return ADMIN_GROUPS;
  return ADMIN_GROUPS.map((group) => ({
    ...group,
    items: group.items.filter((item) =>
      [item.label, item.desc, item.key, item.groupLabel, ...(item.keywords ?? [])]
        .join(' ')
        .toLowerCase()
        .includes(needle)
    )
  })).filter((group) => group.items.length > 0);
}

export const TAB_KEYS = ADMIN_TABS.map((item) => item.key);

export function isAdminTab(value: string): value is AdminTab {
  return (TAB_KEYS as string[]).includes(value);
}
