import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath, URL } from 'node:url';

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
    reportCompressedSize: true
  },
  server: {
    port: 5173,
    strictPort: true,
    proxy: {
      // 开发期把 /api 与站点托管请求转发到本地 Rust 服务
      '/api': { target: 'http://127.0.0.1:8790', changeOrigin: false },
      '/s': { target: 'http://127.0.0.1:8790', changeOrigin: false }
    }
  }
});

