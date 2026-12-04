/**
 * 独立打赏页的单文件构建配置。
 *
 * 目标产物：`web/dist-donate/donate.html` —— 一个**零外部依赖**的 HTML：
 * 样式、脚本（含收款码像素数据的动态模块）全部内联，双击即可打开，
 * 也可以直接作为 Release 附件分发。
 *
 * 与主构建（`vite.config.ts`）的区别：
 * - 单入口 `donate.html`，只打独立打赏页，不带门户/后台代码；
 * - `inlineDynamicImports` 把 `$lib/assets/donationQrPixels` 这个按需 chunk
 *   并进主脚本，否则单文件不成立；
 * - 自定义插件在 `generateBundle` 阶段把外链的 JS/CSS 换成就地内联，
 *   并删除其余产物，确保输出目录里只剩一个 HTML。
 */
import { defineConfig, type Plugin } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));

/** 把内联进 <script>/<style> 的内容做最小转义，避免提前闭合标签。 */
function escapeInline(source: string, tag: 'script' | 'style'): string {
  const pattern = new RegExp(`</${tag}`, 'gi');
  return source.replace(pattern, (match) => `\\u003C${match.slice(1)}`);
}

function inlineSingleFile(): Plugin {
  return {
    name: 'onesite:inline-single-file',
    enforce: 'post',
    generateBundle(_options, bundle) {
      const htmlName = Object.keys(bundle).find((name) => name.endsWith('.html'));
      if (!htmlName) throw new Error('单文件构建：未找到 HTML 入口产物');
      const htmlAsset = bundle[htmlName];
      if (htmlAsset.type !== 'asset') throw new Error('单文件构建：HTML 产物类型异常');
      let html = String(htmlAsset.source);

      const scripts: string[] = [];
      const styles: string[] = [];
      for (const [name, item] of Object.entries(bundle)) {
        if (item.type === 'chunk') {
          // Vite 的 import-analysis 会把动态 import 包成
          // `__vitePreload(fn, __VITE_PRELOAD__)`，deps 占位符在单文件构建里
          // 不会被替换掉（没有独立的 preload 产物），这里补成 `void 0`，
          // 让 preload 包装直接跳过依赖预加载，只执行目标模块。
          scripts.push(item.code.replace(/__VITE_PRELOAD__/g, 'void 0'));
        } else if (item.type === 'asset' && name.endsWith('.css')) {
          styles.push(String(item.source));
        }
      }
      if (scripts.length === 0) throw new Error('单文件构建：没有可内联的脚本');

      // 摘掉对外的 script / stylesheet / modulepreload 引用
      html = html.replace(/<script[^>]*\ssrc="[^"]*"[^>]*>\s*<\/script>\s*/gi, '');
      html = html.replace(/<link[^>]*\srel="(?:stylesheet|modulepreload)"[^>]*>\s*/gi, '');

      const styleTag = styles.length
        ? `<style>\n${styles.map((css) => escapeInline(css, 'style')).join('\n')}\n</style>\n`
        : '';
      const scriptTag = `<script type="module">\n${scripts
        .map((code) => escapeInline(code, 'script'))
        .join('\n')}\n</script>\n`;

      html = html.includes('</head>') ? html.replace('</head>', `${styleTag}  </head>`) : `${styleTag}${html}`;
      html = html.includes('</body>')
        ? html.replace('</body>', `${scriptTag}  </body>`)
        : `${html}${scriptTag}`;

      htmlAsset.source = html;

      // 单文件产物：删掉其余吐出物
      for (const name of Object.keys(bundle)) {
        if (name !== htmlName) delete bundle[name];
      }
      this.warn(`单文件打赏页已生成：${htmlName}（${(html.length / 1024).toFixed(1)} KB）`);
    },
  };
}

export default defineConfig({
  plugins: [svelte(), inlineSingleFile()],
  resolve: {
    alias: {
      $lib: path.resolve(here, './src/lib'),
      $routes: path.resolve(here, './src/routes'),
      $styles: path.resolve(here, './src/styles'),
    },
  },
  build: {
    outDir: './dist-donate',
    emptyOutDir: true,
    target: 'es2022',
    cssCodeSplit: false,
    assetsInlineLimit: 0,
    // 单文件里没有可预加载的外部 chunk，关掉后 import-analysis 不会再注入
    // `__vitePreload` 包装，避免内联脚本里残留 `__VITE_PRELOAD__` 标识符。
    modulePreload: false,
    sourcemap: false,
    chunkSizeWarningLimit: 4096,
    rollupOptions: {
      input: path.resolve(here, './donate.html'),
      output: {
        inlineDynamicImports: true,
        entryFileNames: 'donate.js',
        assetFileNames: 'donate.[ext]',
      },
    },
  },
});
