/*
 * OneSite 客户端源码运行时（source-runtime）
 * ---------------------------------------------------------------------------
 * 目标：站点以「前端源码包」（未构建的 Vite / TS / JSX 工程）形式上传后，
 *      不再要求服务器装 node / npm / esbuild，也不需要服务器做任何计算，
 *      直接在访问者的浏览器里完成「解析源码 → 转译 → 打包 → 执行」。
 *
 * 组成：
 *   1. esbuild-wasm：从 CDN 取 wasm 版 esbuild（JS API 走 CDN，wasm 二进制走本站
 *      /runtime/esbuild.wasm，两者版本必须一致）。
 *   2. 依赖解析插件：把源码里的相对路径导入映射到站点真实 URL（HTTP 取源码），
 *      把裸模块（three、react…）映射到 esm.sh，并按需递归抓取，最终打包成单文件。
 *   3. 资源插件：图片 / 字体 / 模型等被 import 时转成 data URL，避免相对路径失效。
 *
 * 该脚本只在本站 source 站点入口页被注入，普通静态站点不会加载。
 * 配置由服务端注入到 <script id="onesite-source" type="application/json">。
 */
(function () {
  'use strict';

  var CONFIG_ID = 'onesite-source';
  var BOOT_ID = 'onesite-source-boot';
  var DEFAULT_ESBUILD = '0.24.2';
  var DEFAULT_CDN = 'https://esm.sh';

  var textCache = new Map();

  function log() {
    if (!window.location.search.includes('onesite_debug=1')) return;
    try {
      var args = Array.prototype.slice.call(arguments);
      console.debug.apply(console, ['[onesite-runtime]'].concat(args));
    } catch (err) {
      /* 忽略 */
    }
  }

  function readConfig() {
    var el = document.getElementById(CONFIG_ID);
    if (!el) return null;
    try {
      return JSON.parse(el.textContent || '{}');
    } catch (err) {
      return null;
    }
  }

  function removeBoot() {
    var boot = document.getElementById(BOOT_ID);
    if (boot && boot.parentNode) boot.parentNode.removeChild(boot);
  }

  function panel(title, lines) {
    removeBoot();
    var box = document.createElement('div');
    box.setAttribute('data-onesite-runtime-error', '');
    box.style.cssText = [
      'position:fixed', 'inset:0', 'z-index:2147483647', 'overflow:auto',
      'margin:0', 'padding:32px', 'box-sizing:border-box',
      'background:#0f1116', 'color:#e6e8ee',
      'font:13px/1.65 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace'
    ].join(';');

    var h = document.createElement('div');
    h.textContent = title;
    h.style.cssText = 'font-size:15px;font-weight:600;color:#ff8f8f;margin-bottom:16px';
    box.appendChild(h);

    var pre = document.createElement('pre');
    pre.textContent = lines.join('\n');
    pre.style.cssText = 'white-space:pre-wrap;word-break:break-word;margin:0';
    box.appendChild(pre);

    var tip = document.createElement('div');
    tip.textContent = '提示：客户端构建需要访问依赖 CDN（默认 ' + DEFAULT_CDN +
      '）。内网或离线环境可设置环境变量 ONESITE_RUNTIME_CDN 指向自建镜像后重启服务；' +
      '源码里只要出现 .vue / .svelte 单文件组件，仍需先本地构建后上传。';
    tip.style.cssText = 'margin-top:18px;color:#8b93a3;font-size:12px';
    box.appendChild(tip);

    document.body.appendChild(box);
  }

  function fail(title, lines) {
    panel(title, Array.isArray(lines) ? lines : [String(lines)]);
  }

  // 判断扩展名（去掉 query / hash）
  function extOf(url) {
    var path = url;
    var cut = path.search(/[?#]/);
    if (cut >= 0) path = path.slice(0, cut);
    var slash = path.lastIndexOf('/');
    var name = slash >= 0 ? path.slice(slash + 1) : path;
    var dot = name.lastIndexOf('.');
    if (dot <= 0) return '';
    return name.slice(dot).toLowerCase();
  }

  var JS_LOADERS = {
    '.js': 'js', '.mjs': 'js', '.cjs': 'js',
    '.jsx': 'jsx', '.ts': 'ts', '.mts': 'ts', '.cts': 'ts',
    '.tsx': 'tsx', '.json': 'json', '.css': 'css',
    '.txt': 'text', '.md': 'text', '.csv': 'text', '.xml': 'text',
    // 着色器与字符串资源按文本内联，常见于 three.js 工程。
    '.glsl': 'text', '.vert': 'text', '.frag': 'text', '.wgsl': 'text'
  };

  // Vite 风格的导入查询串：`?raw` 取原始字符串，`?url` / `?inline` 取可用 URL。
  function queryOf(url) {
    var cut = url.search(/[?#]/);
    return cut >= 0 ? url.slice(cut).toLowerCase() : '';
  }

  // 被 import 时希望拿到“可直接使用的 URL”的资源：统一转 data URL。
  var DATA_URL_EXT = [
    '.png', '.jpg', '.jpeg', '.gif', '.webp', '.avif', '.ico', '.bmp', '.svg',
    '.woff', '.woff2', '.ttf', '.otf', '.eot',
    '.mp3', '.wav', '.ogg', '.flac', '.aac', '.m4a',
    '.mp4', '.webm', '.mov',
    '.glb', '.gltf', '.bin', '.hdr', '.exr', '.ktx2', '.basis',
    '.wasm', '.pdf'
  ];

  var MIME = {
    '.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg',
    '.gif': 'image/gif', '.webp': 'image/webp', '.avif': 'image/avif',
    '.ico': 'image/x-icon', '.bmp': 'image/bmp', '.svg': 'image/svg+xml',
    '.woff': 'font/woff', '.woff2': 'font/woff2', '.ttf': 'font/ttf',
    '.otf': 'font/otf', '.eot': 'application/vnd.ms-fontobject',
    '.mp3': 'audio/mpeg', '.wav': 'audio/wav', '.ogg': 'audio/ogg',
    '.flac': 'audio/flac', '.aac': 'audio/aac', '.m4a': 'audio/mp4',
    '.mp4': 'video/mp4', '.webm': 'video/webm', '.mov': 'video/quicktime',
    '.glb': 'model/gltf-binary', '.gltf': 'model/gltf+json',
    '.hdr': 'image/vnd.radiance', '.ktx2': 'image/ktx2',
    '.wasm': 'application/wasm', '.pdf': 'application/pdf'
  };

  function isDataUrlExt(ext) {
    return DATA_URL_EXT.indexOf(ext) >= 0;
  }

  function toFetchOptions(url) {
    // 同源请求带上 Cookie（站点可能有鉴权）；跨域 CDN 必须 omit——
    // 带 include 时浏览器会拒绝 `Access-Control-Allow-Origin: *` 的响应。
    var sameOrigin = true;
    try {
      sameOrigin = new URL(url, window.location.href).origin === window.location.origin;
    } catch (err) {
      sameOrigin = false;
    }
    return { credentials: sameOrigin ? 'include' : 'omit', cache: 'default' };
  }

  async function fetchText(url) {
    if (textCache.has(url)) return textCache.get(url);
    var res = await fetch(url, toFetchOptions(url));
    if (!res.ok) {
      throw new Error('请求源码失败：' + res.status + ' ' + res.statusText + '\n' + url);
    }
    var text = await res.text();
    textCache.set(url, text);
    return text;
  }

  // 源文件里常常省略扩展名（import "./util"），这里按候选顺序探测真实文件。
  var RESOLVE_EXTS = ['.ts', '.tsx', '.js', '.jsx', '.mjs', '.cjs', '.json', '.css'];
  var missCache = new Set();

  function hasKnownExt(url) {
    var ext = extOf(url);
    return JS_LOADERS[ext] !== undefined || isDataUrlExt(ext);
  }

  function sameOriginAs(url) {
    try {
      return new URL(url, window.location.href).origin === window.location.origin;
    } catch (err) {
      return false;
    }
  }

  async function existsInSite(url) {
    if (textCache.has(url)) return true;
    if (missCache.has(url)) return false;
    var res = await fetch(url, {
      method: 'HEAD',
      credentials: sameOriginAs(url) ? 'include' : 'omit',
      cache: 'default'
    });
    if (res.ok) return true;
    missCache.add(url);
    return false;
  }

  async function probeModuleUrl(url) {
    if (!sameOriginAs(url) || hasKnownExt(url)) return url;

    var trimmed = url.replace(/\/+$/, '');
    var candidates = [];
    RESOLVE_EXTS.forEach(function (ext) {
      candidates.push(trimmed + ext);
    });
    RESOLVE_EXTS.forEach(function (ext) {
      candidates.push(trimmed + '/index' + ext);
    });

    for (var i = 0; i < candidates.length; i += 1) {
      if (await existsInSite(candidates[i])) return candidates[i];
    }
    throw new Error(
      '无法解析模块：' + url + '\n' +
      '已尝试补全扩展名（' + RESOLVE_EXTS.join(' ') + '）与目录 index 文件，均不存在。'
    );
  }

  async function fetchBinary(url) {
    var res = await fetch(url, toFetchOptions(url));
    if (!res.ok) {
      throw new Error('请求资源失败：' + res.status + ' ' + res.statusText + '\n' + url);
    }
    return new Uint8Array(await res.arrayBuffer());
  }

  // package.json → { name: version }，用于让 esm.sh 用上项目声明的版本。
  async function readStaleDeps(rootUrl) {
    try {
      var raw = await fetchText(new URL('package.json', rootUrl).href);
      var pkg = JSON.parse(raw);
      var deps = {};
      ['dependencies', 'devDependencies', 'peerDependencies'].forEach(function (key) {
        var group = pkg[key];
        if (!group || typeof group !== 'object') return;
        Object.keys(group).forEach(function (name) {
          var version = String(group[name] || '').trim();
          // 只认明确的语义版本，workspace / file / link 之类交给 CDN 兜底。
          if (/^[\^~=v]?\d/.test(version)) {
            if (!deps[name]) deps[name] = version.replace(/^[\^~=v]/, '');
          }
        });
      });
      return deps;
    } catch (err) {
      return {};
    }
  }

  function cdnSpecifier(spec, cdn, deps) {
    // 裸模块 → CDN；带子路径（three/addons/...）保留子路径。
    var parts = spec.split('/');
    var name = parts[0].charAt(0) === '@' ? parts.slice(0, 2).join('/') : parts[0];
    var rest = spec.slice(name.length);
    var version = deps[name];
    var target = cdn.replace(/\/+$/, '') + '/' + name + (version ? '@' + version : '') + rest;
    // bundle：让 CDN 把它自己的依赖树打成一个文件，减少往返。
    var sep = target.indexOf('?') >= 0 ? '&' : '?';
    return target + sep + 'bundle&target=es2022&dev=false';
  }

  async function resolveEsbuild(cfg) {
    var cdn = (cfg.cdn || DEFAULT_CDN).replace(/\/+$/, '');
    var version = cfg.esbuild || DEFAULT_ESBUILD;
    var candidates = [
      cfg.api || '',
      cdn + '/esbuild-wasm@' + version
    ].filter(Boolean);

    var lastErr = null;
    for (var i = 0; i < candidates.length; i += 1) {
      try {
        var mod = await import(/* @vite-ignore */ candidates[i]);
        var es = mod && typeof mod.build === 'function' ? mod : (mod && mod.default ? mod.default : mod);
        if (es && typeof es.build === 'function') {
          log('esbuild 加载成功', candidates[i]);
          return es;
        }
        lastErr = new Error('CDN 返回的模块不含 esbuild API：' + candidates[i]);
      } catch (err) {
        lastErr = err;
      }
    }
    throw lastErr || new Error('无法加载 esbuild-wasm');
  }

  function makePlugin(ctx) {
    var entryUrl = ctx.entryUrl;
    var deps = ctx.deps;

    return {
      name: 'onesite-source',
      setup: function (build) {
        build.onResolve({ filter: /.*/ }, async function (args) {
          var path = args.path;
          if (path === 'onesite-entry') {
            return { path: entryUrl, namespace: 'onesite' };
          }
          if (path.indexOf('data:') === 0 || path.indexOf('blob:') === 0) {
            return { path: path, external: true };
          }
          if (path.indexOf('node:') === 0) {
            return { path: path, external: true };
          }
          if (/^(https?:)?\/\//.test(path) || path.charAt(0) === '/' || path.charAt(0) === '.') {
            var base = args.importer || entryUrl;
            var resolved = new URL(path, base).href;
            // 站内导入经常省略扩展名，逐个探测真实文件名后再交给 onLoad。
            return { path: await probeModuleUrl(resolved), namespace: 'onesite' };
          }
          return { path: cdnSpecifier(path, ctx.cdn, deps), namespace: 'onesite' };
        });

        build.onLoad({ filter: /.*/, namespace: 'onesite' }, async function (args) {
          var url = args.path;
          if (url.indexOf('data:') === 0) {
            return { contents: '', loader: 'js' };
          }
          var ext = extOf(url);
          if (ext === '.vue' || ext === '.svelte') {
            // 单文件组件需要框架自带的编译器，浏览器端运行时未内置，直接给出明确原因。
            throw new Error(
              '暂不支持在浏览器内编译 ' + ext + ' 单文件组件：' + url +
              '\n请先本地构建后上传构建产物，或把入口改为 .ts / .tsx / .jsx。'
            );
          }
          var query = queryOf(url);
          if (query.indexOf('raw') >= 0) {
            return { contents: await fetchText(url), loader: 'text' };
          }
          if (isDataUrlExt(ext) || query.indexOf('url') >= 0 || query.indexOf('inline') >= 0) {
            var bytes = await fetchBinary(url);
            return { contents: bytes, loader: 'dataurl' };
          }
          var text = await fetchText(url);
          var loader = JS_LOADERS[ext] || 'js';
          if (loader === 'json') {
            try {
              JSON.parse(text);
            } catch (err) {
              return { contents: text, loader: 'text' };
            }
          }
          return { contents: text, loader: loader, resolveDir: undefined };
        });
      }
    };
  }

  function formatMessages(messages) {
    if (!messages || !messages.length) return [];
    return messages.slice(0, 12).map(function (m) {
      var where = '';
      if (m.location && m.location.file) {
        where = '\n  ' + m.location.file +
          (m.location.line ? ':' + m.location.line + ':' + (m.location.column || 0) : '');
      }
      return '· ' + (m.text || String(m)) + where;
    });
  }

  function summarize(err) {
    if (!err) return ['未知错误'];
    if (Array.isArray(err.errors) && err.errors.length) {
      return formatMessages(err.errors);
    }
    if (err.message) return [String(err.message)];
    return [String(err)];
  }

  async function run() {
    var cfg = readConfig();
    if (!cfg || !cfg.entry) return;

    var entryUrl = new URL(cfg.entry, window.location.href).href;
    var rootUrl = new URL(cfg.root || '/', window.location.origin).href;
    var cdn = cfg.cdn || DEFAULT_CDN;

    var esbuild = await resolveEsbuild(cfg);
    var wasmUrl = new URL(cfg.wasm || '/runtime/esbuild.wasm', window.location.origin).href;
    try {
      // 注意：initialize() 只认 wasmURL / worker / workerURL 等少数选项，
      // 多传 logLevel 之类会直接抛错（esbuild-wasm 会拒绝未知选项）。
      await esbuild.initialize({ wasmURL: wasmUrl, worker: false });
    } catch (err) {
      // 只有“重复初始化”可以忽略；其余失败必须抛出，否则后续 build 只会给出误导性报错。
      if (!/already been called|already called|has been called/i.test(String(err && err.message))) {
        throw err;
      }
    }

    var deps = await readStaleDeps(rootUrl);
    log('依赖清单', deps);

    var baseUrl = new URL(cfg.base || '/', window.location.origin).href;
    var env = {
      MODE: 'production',
      DEV: false,
      PROD: true,
      SSR: false,
      BASE_URL: cfg.base || '/'
    };

    var result = await esbuild.build({
      entryPoints: ['onesite-entry'],
      bundle: true,
      write: false,
      format: 'esm',
      platform: 'browser',
      target: cfg.target || 'es2022',
      outfile: 'onesite-app.js',
      jsx: cfg.jsx || 'automatic',
      jsxImportSource: cfg.jsxImportSource || 'react',
      charset: 'utf8',
      treeShaking: true,
      sourcemap: false,
      minify: false,
      logLevel: 'silent',
      mainFields: ['browser', 'module', 'main'],
      conditions: ['browser', 'import', 'module', 'default'],
      define: {
        'process.env.NODE_ENV': '"production"',
        'import.meta.env': JSON.stringify(env),
        global: 'globalThis'
      },
      plugins: [makePlugin({ entryUrl: entryUrl, cdn: cdn, deps: deps })]
    });

    var js = '';
    var css = '';
    (result.outputFiles || []).forEach(function (file) {
      if (/\.css$/.test(file.path)) css += file.text;
      else if (/\.(m?js)$/.test(file.path)) js += file.text;
    });

    if (css) {
      var style = document.createElement('style');
      style.setAttribute('data-onesite-runtime-style', '');
      style.textContent = css;
      document.head.appendChild(style);
    }

    if (!js) {
      throw new Error('入口 ' + cfg.entry + ' 没有产出任何脚本，请检查入口文件内容');
    }

    // 源码里 new URL('./x.png', import.meta.url) 依赖 import.meta.url 指向真实文件；
    // 打包结果是 blob 模块，这里把 import.meta.url 还原成入口真实地址，保证相对解析正确。
    js = js.split('import.meta.url').join(JSON.stringify(entryUrl));

    var blobUrl = URL.createObjectURL(new Blob([js], { type: 'text/javascript' }));
    log('构建完成，执行入口模块', cfg.entry);
    removeBoot();
    await import(/* @vite-ignore */ blobUrl);
  }

  function boot() {
    run().catch(function (err) {
      var lines = summarize(err);
      if (window.location.search.includes('onesite_debug=1') && err && err.stack) {
        lines.push('');
        lines.push(String(err.stack));
      }
      fail('客户端构建失败：' + (err && err.message ? err.message.split('\n')[0] : '未知错误'), lines);
      log('失败', err);
    });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot, { once: true });
  } else {
    boot();
  }
})();
