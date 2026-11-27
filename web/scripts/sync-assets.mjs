// 构建后同步：web/dist -> crates/onesite-server/assets（rust-embed 内嵌目录）
// 保持 `npm run build` 一条命令即可完成「构建 + 内嵌目录更新」，避免手工复制遗漏。
import { cp, rm, readdir, stat } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const webRoot = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const src = path.join(webRoot, 'dist');
const dest = path.resolve(webRoot, '../crates/onesite-server/assets');

if (!existsSync(src)) {
  console.error(`[sync-assets] 未找到构建产物目录: ${src}`);
  process.exit(1);
}

await rm(dest, { recursive: true, force: true });
await cp(src, dest, { recursive: true });

const walk = async (dir, prefix = '') => {
  const entries = await readdir(dir, { withFileTypes: true });
  const rows = [];
  for (const entry of entries.sort((a, b) => a.name.localeCompare(b.name))) {
    const full = path.join(dir, entry.name);
    const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
    if (entry.isDirectory()) rows.push(...(await walk(full, rel)));
    else rows.push({ rel, size: (await stat(full)).size });
  }
  return rows;
};

const rows = await walk(dest);
const total = rows.reduce((sum, r) => sum + r.size, 0);
console.log(`[sync-assets] ${src} -> ${dest}`);
for (const r of rows) console.log(`  ${r.rel.padEnd(34)} ${(r.size / 1024).toFixed(2)} kB`);
console.log(`[sync-assets] 共 ${rows.length} 个文件，合计 ${(total / 1024).toFixed(2)} kB`);
