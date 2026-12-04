import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath, URL } from 'node:url';

// 开发期接口目标：默认本机 8790，也可用 ONESITE_API_TARGET 指向局域网部署实例
const apiTarget = process.env.ONESITE_API_TARGET || 'http://127.0.0.1:8790';

// 构建产物直接落到 onesite-server 的 rust-embed 目录，
// 这样 `cargo build` 会把前端一起编进二进制，运行时零磁盘依赖。
export default defineConfig({
  plugins: [svelte()],
  resolve: {
    alias: {
      $lib: fileURLToPath(new URL('./src/lib', import.meta.url)),
      $routes: fileURLToPath(new URL('./src/routes', import.meta.url)),
      $styles: fileURLToPath(new URL('./src/styles', import.meta.url))
    }
  },
  build: {
    outDir: fileURLToPath(new URL('./dist', import.meta.url)),
    emptyOutDir: true,
    target: 'es2022',
    cssCodeSplit: false,
    assetsInlineLimit: 2048,
    sourcemap: false,
    reportCompressedSize: true,
    // 打赏收款码的像素数据是一个独立 chunk（约 1.9MB 的 base64 文本），
    // 由 `$lib/qrPixels` 动态 import，只在用户打开打赏弹层时才加载，不影响首屏。
    // 该体积是有意为之（用代码替代图片资源），因此放宽体积告警阈值。
    chunkSizeWarningLimit: 2048
  },
  server: {
    port: 5173,
    strictPort: true,
    proxy: {
      // 开发期把 /api 与站点托管请求转发到本地 Rust 服务
      '/api': { target: apiTarget, changeOrigin: false },
      // 注意：必须带尾斜杠，否则 /src/* 会被误代理到后端导致开发页白屏
      '/s/': { target: apiTarget, changeOrigin: false },
      '/icons/': { target: apiTarget, changeOrigin: false }
    }
  }
});

