import type { Site, TechTag } from './types';

/** 技术标签的分组顺序与中文名，门户详情与后台详情共用。 */
const TECH_GROUPS: { key: string; label: string }[] = [
  { key: 'kind', label: '站点类型' },
  { key: 'language', label: '程序语言' },
  { key: 'framework', label: '前端框架' },
  { key: 'build', label: '构建方式' },
  { key: 'database', label: '数据库' },
  { key: 'standard', label: 'Web 标准' },
  { key: 'feature', label: '页面库' }
];

interface TechGroupView {
  label: string;
  items: TechTag[];
}

/** 按组整理技术标签，空组直接丢弃。 */
export function techGroups(site: Site | null | undefined): TechGroupView[] {
  const tags = site?.tech ?? [];
  return TECH_GROUPS.map((group) => ({
    label: group.label,
    items: tags.filter((tag) => tag.group === group.key)
  })).filter((group) => group.items.length > 0);
}
