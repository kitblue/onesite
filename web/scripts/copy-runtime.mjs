// 把 esbuild-wasm 的 wasm 二进制同步到 public/runtime/，
// 让「客户端源码运行时」以同源方式加载 wasm，不依赖第三方 CDN 托管二进制。
// 版本必须与 source-runtime.js 里的 DEFAULT_ESBUILD 保持一致（都取自 package.json 的 devDependency）。
import { copyFile, mkdir, stat } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const webRoot = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const from = path.join(webRoot, 'node_modules/esbuild-wasm/esbuild.wasm');
const toDir = path.join(webRoot, 'public/runtime');
const to = path.join(toDir, 'esbuild.wasm');

if (!existsSync(from)) {
  console.error(`[copy-runtime] 缺少 ${from}，请先 npm install`);
  process.exit(1);
}

await mkdir(toDir, { recursive: true });
await copyFile(from, to);
const info = await stat(to);
console.log(`[copy-runtime] ${from} -> ${to} (${(info.size / 1024 / 1024).toFixed(2)} MB)`);
