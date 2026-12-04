/**
 * 独立打赏页入口：只挂载打赏视图，不加载门户/后台脚本。
 *
 * 这份入口有两个用途：
 * 1. `/donate` 路由 —— 与主应用共用同一份 SPA 产物；
 * 2. 自包含单文件产物 —— `npm run build:donate` 用它产出内联了样式、脚本与
 *    收款码像素数据的单个 HTML，可离线双击打开或单独分发。
 */
import { mount } from 'svelte';
import Donate from './routes/Donate.svelte';
import '$styles/tokens.css';
import '$styles/base.css';
import { getThemeMode, setThemeMode } from '$lib/theme';

// 独立页不读取后台配置：沿用本地存储 / 系统偏好即可
setThemeMode(getThemeMode());

// 跟随系统主题切换（仅 auto 模式生效）
const darkQuery = window.matchMedia('(prefers-color-scheme: dark)');
darkQuery.addEventListener('change', () => {
  if (getThemeMode() === 'auto') setThemeMode('auto');
});

const target = document.getElementById('app');
if (!target) throw new Error('挂载 #app 未找到!');
const app = mount(Donate, { target });
export default app;
