import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

/**
 * Svelte 编译配置。
 * - 供 `vite build` 与 `svelte-check` 共用，避免类型检查再去解析 vite.config.ts。
 * - 目前组件只用原生 CSS 与 TypeScript，vitePreprocess 保留为后续扩展位。
 */
export default {
  preprocess: vitePreprocess()
};
