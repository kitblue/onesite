import { mount } from 'svelte';
import App from './App.svelte';
import '$styles/tokens.css';
import '$styles/base.css';
import '$styles/components.css';
import '$styles/admin.css';

const target = document.getElementById('app');
if (!target) {
  throw new Error('挂载节点 #app 不存在');
}

const app = mount(App, { target });

export default app;
