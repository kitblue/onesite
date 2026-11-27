/** 后台视图标识与导航元数据。 */
import type { IconName } from '$lib/icons';

export type AdminTab =
  | 'overview'
  | 'sites'
  | 'categories'
  | 'users'
  | 'storage'
  | 'source'
  | 'logs'
  | 'backups'
  | 'settings';

export interface TabMeta {
  key: AdminTab;
  label: string;
  icon: IconName;
  desc: string;
}

export const ADMIN_TABS: TabMeta[] = [
  { key: 'overview', label: '概览', icon: 'home', desc: '关键指标与最近操作' },
  { key: 'sites', label: '站点', icon: 'globe', desc: '站点增删改与排序' },
  { key: 'categories', label: '分类', icon: 'grid', desc: '分类维护、计数与排序' },
  { key: 'users', label: '用户', icon: 'user', desc: '账号、角色与口令重置' },
  { key: 'storage', label: '数据目录', icon: 'folder', desc: '托管目录浏览与站点根识别' },
  { key: 'logs', label: '日志', icon: 'terminal', desc: '运行日志检索与级别筛选' },
  { key: 'backups', label: '备份', icon: 'shield', desc: '导出、导入与恢复' },
  { key: 'settings', label: '设置', icon: 'sliders', desc: '门户与托管配置' }
];

export const TAB_KEYS = ADMIN_TABS.map((item) => item.key);

export function isAdminTab(value: string): value is AdminTab {
  return (TAB_KEYS as string[]).includes(value);
}
