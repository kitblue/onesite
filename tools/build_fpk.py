#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""OneSite fpk 打包脚本（单二进制，无外部运行时依赖）。

用法：
    python tools/build_fpk.py                        # 产物 dist/onesite-3.0.0.fpk
    python tools/build_fpk.py --version 3.0.1
    python tools/build_fpk.py --bin <onesite-server 路径>

要点：
    * 只读复用 2.x 模板目录 ../fpk/onesite（manifest / ICON / app-ui / config / wizard-uninstall），
      不修改模板本身；
    * cmd/config、cmd/service、cmd/package、cmd/config_init、cmd/config_callback、
      wizard/{install,config} 由本脚本重写；
    * app.tgz 内放 bin/onesite-server 与 ui/（config + index.html + images），
      与 fnvault 一致：桌面图标由应用目录下的 ui/images 渲染，只放 fpk 顶层不会安装；
    * manifest 整份由本脚本重写（不继承模板旧文案）：version / checksum / desc /
      changelog / os_min_version / disable_authorization_path 全部显式声明，
      service_port=8790、desktop_uidir=ui + desktop_applaunchname=onesite.Application。
"""
import argparse
import hashlib
import io
import json
import os
import re
import shutil
import sys
import tarfile

HERE = os.path.dirname(os.path.abspath(__file__))
PROJ = os.path.dirname(HERE)
TEMPLATE = os.path.join(os.path.dirname(PROJ), "fpk", "onesite")
STAGE = os.path.join(PROJ, "build", "fpk")
DIST = os.path.join(PROJ, "dist")
DEFAULT_BIN = os.path.expanduser(
    "~/.cargo-target/onesite-v3/x86_64-unknown-linux-musl/release/onesite-server"
)
MTIME = 1700000000
MAX_FPK_BYTES = 8 * 1024 * 1024
DEFAULT_VERSION = "3.0.0"
DESKTOP_APP = "onesite.Application"

# 应用中心列表与桌面图标共用的对外介绍：只讲功能，不描述实现方式。
MANIFEST_DESC = (
    "上传压缩包即可自动建站上线，自动改写包内资源引用，静态站、SPA、Vue/React 产物与 H5 游戏"
    "都能直接运行，上传上限可在设置中调整；站点建好自动进入导航门户，支持搜索、分类、图标与"
    "点击统计；后台可看站点技术信息、管理分类与用户、调整常规设置、查看存储路径；支持飞牛"
    "桌面图标一键进入。默认账号 admin，默认口令 123456，首次登录需修改口令。"
)

# 对齐 fnvault 的更新说明形态：每个版本一行 `x.y.z: 说明`，应用中心与商店按行展示
MANIFEST_CHANGELOGS = [
    "0.1.11: 资源包导入与站点链接完善。① 导入支持覆盖现有站点：替换全部文件并重扫技术指纹，"
    "保留地址、图标、分类与排序，失败自动回滚。② 服务器目录导入支持直接选择 .zip。③ 建站资源包"
    "自动识别名称、描述与图标，直接显示在门户卡片。④ 托管站点统一保存站内路径 /s/<slug>/，换域名"
    "或反代后链接仍有效，复制链接补全当前访问地址。⑤ 导入弹窗仅保留上传 zip 与服务器目录两种方式，"
    "移除服务端源码构建入口。⑥ zip 兼容性加强：反斜杠、大小写入口、百分号编码与空格路径，危险条目"
    "与 .git、node_modules 等目录自动跳过。",
    "0.1.10: 前台站点卡片紧凑化。① 图标与标题、站点地址同排，去掉重复的「暂无描述」占位，"
    "有简介时才展示；标题在窄卡片中最多两行。② 新增站点地址副标题，保留分类、访问数与置顶标记。"
    "③ 卡片内边距与高度压缩，桌面端一行由 4 张增至 5 张；骨架屏与响应式断点同步调整。",
    "0.1.9: 门户与后台界面重做。① 门户 Hero 增加眉标与点阵背景，统计合并为玻璃面板，站点"
    "卡片补充分类、点击数、悬浮箭头与顶部渐变条。② 后台侧栏按工作台、内容管理、系统维护分组，"
    "顶栏与品牌标识强化，登录页改为双栏品牌场景。③ 明暗主题统一设计令牌、阴影层级、焦点环与"
    "组件微交互，修复主题切换图标方向。④ 修复开发代理误吞 /src 导致预览白屏。",
    "0.1.8: 未构建的前端源码工程可直接建站。① 入口为 .ts/.tsx/.jsx 或 /src/*.js 的 Vite、"
    "TypeScript 工程，上传后由访问者浏览器现场转译打包，NAS 上不安装 Node、不做编译。② 站点"
    "支持结论由「不支持」改为「浏览器端可运行」，列表与详情直接显示。③ 相对导入自动补扩展名，"
    "裸模块按依赖版本从 CDN 解析，CSS 自动注入，图片与模型等资源自动内联。④ 站点图标支持粘贴、"
    "本地上传、网络地址三种方式。⑤ 数据目录设置默认显示真实路径。",
    "0.1.7: 目录路径按飞牛应用规范对齐。① 目录变量不再自己拼装：${APPSHARE} 取飞牛下发的"
    "TRIM_DATA_SHARE_PATHS（我的应用数据/OneSite），${VOL} 取 TRIM_APPDEST_VOL，并新增 "
    "${APPSHARE_ROOT} / ${APPDATA} / ${APPDEST} / ${APPHOME} 四个变量。② 默认数据目录由 "
    "${APPSHARE}/OneSite 改为 ${APPSHARE}，不再重复拼共享名。③ 旧版本写入的默认表达式自动迁移，"
    "无需手动改设置。④ 数据目录页同时展示变量表达式与本机展开后的真实路径。",
    "0.1.6: 升级自动重识别与目录可配置。① 升级后自动按新规则重扫既有站点，以前判为不支持、"
    "现在能跑的站点会自动转为支持，同时刷新技术信息缓存，变化写入审计日志。② 数据目录与备份"
    "目录可在后台设置，支持 ${VOL}、${APPSHARE} 变量，默认数据卷自动探测，不再写死 vol1。"
    "③ 站点列表新增「性质 / 运行 / 支持」，可识别站点形态与资源包类型（前端框架、游戏引擎、"
    "文档站、数据可视化等），并给出支持程度与处置提示。④ zip 建站自动命名：英文优先、纯中文"
    "转拼音、重名加序号；包内唯一入口目录自动提升。⑤ 路径改写按 HTML/CSS/JS 分治，不再误伤 "
    "JS 里的 \"/\" 与 split(\"/\")。⑥ 上传放宽到单文件 256MB、总量 2GB，并补充模型、时序库、"
    "3D 模型、字幕等 MIME。⑦ 前台门户精简为图标、名称与简介。",
    "0.1.5: 静态站托管对齐 Web 服务器语义。① 响应头补齐 CORS（ACAO/ACAM/ACAH/ACEH/"
    "Max-Age）与 CORP，OPTIONS 预检返回 204，跨域站点与带 Range 的预检不再被浏览器拦截。"
    "② 新增设置项 hosting.cross_origin_isolation（默认关闭），开启后输出 COOP same-origin + "
    "COEP require-corp，满足 SharedArrayBuffer / WASM 多线程类 H5 游戏的隔离开关需求。"
    "③ 挂载 gzip + br 压缩层，文本资源自动压缩，206 分段、图片、模型、音视频等已压缩资源跳过。"
    "④ 缓存策略分级：html/json 等入口文件 no-cache，js/css/wasm 等指纹资源 3600s，"
    "图片字体等 604800s。⑤ 支持 If-Range：ETag 强校验与 HTTP-date 校验均可，资源变更后"
    "退回完整 200。⑥ 静态站目录不再外泄版本库与敏感文件，拦截 .git/.svn/.env/*.pem/*.key 等，"
    "越权访问返回 404。⑦ 补充 wasm/glb/gltf/ktx2/pck/unityweb 等 MIME。"
    "⑧ 修复 If-Modified-Since 协商缓存：mtime 带亚秒导致回传同一秒 Last-Modified 仍判为已更新、"
    "永远命中不了 304，现已按 HTTP-date 秒精度对齐。",
    "0.1.4: 建站地址全自动。① 站点地址由系统按站点名称自动生成，同名站点自动追加序号，"
    "后台新建与导入表单不再提供「托管路径」输入项。② 编辑站点不再改动已生效的访问地址，"
    "避免改名后 /s/{slug}/ 链接失效。③ 应用源自检修正：fnpack.json 补齐 schema_version、"
    "source_info、run_as、service_port、icon_url 等 V2 必需字段，飞牛第三方应用源可直接识别。",
    "0.1.3: 上传上限与站点能力完善。① 新增设置项 hosting.max_upload_mb（默认 4096，填 0 不限），"
    "不再硬编码 250MB，改完即时生效。② zip 建站成功后直接给出站点链接，可打开或复制，站点同时"
    "进入导航页。③ 站点详情新增技术信息（程序语言、框架、构建工具、数据库、标准、H5/3D 特征），"
    "支持一键重新探测。④ 扩充托管 MIME，完善静态站与 H5 游戏（wasm/pck/unityweb/glb/ktx2 等）"
    "支持。⑤ 仓库根提供静态 fnpack.json 源索引，飞牛第三方应用源填该地址即可识别安装本应用，"
    "应用自身不对外提供任何源接口。⑥ 新增 /api/storage/paths，可在后台"
    "查看站点、数据与上传的真实目录。⑦ 导入失败提示按连接中断、超限、未登录分别给出处置建议。",
    "0.1.2: 修复安装后桌面图标不生成、应用中心设置项不显示。① ui/（config、index.html、"
    "images/icon_{0}.png）此前只放在 fpk 顶层、未进 app.tgz，安装端不会装到应用目录，"
    "现在随 app.tgz 一起安装，桌面图标点开即进导航页。② config/resource 只保留 data-share "
    "共享卷声明（OneSite，onesite 读写），配合 disable_authorization_path=false，设置页才出现"
    "「授权目录」；授权结果经 TRIM_DATA_ACCESSIBLE_PATHS 下发并在保存后重启生效。"
    "③ manifest 改为飞牛规范的无引号 `key = value` 形态、checksum 尾行，字段值不再被当成带引号"
    "字符串，桌面入口与商店信息按实际值匹配。④ 版本号与 CHANGELOG 同步到 0.1.2。",
    "0.1.1: 桌面图标与应用中心常规设置。① manifest 声明 desktop_uidir=ui 与 "
    "desktop_applaunchname=onesite.Application。② 新增 wizard/config 配置向导与 "
    "cmd/config_init、config_callback 生命周期脚本，可改站点目录、压缩包目录、登录有效期、"
    "反代信任头、HTTPS Cookie、日志级别。③ 后端新增 zip 上传建站 /api/sites/import，安全解压并"
    "自动改写包内引用路径。④ 后台站点管理新增「上传 zip 建站」入口。",
    "0.1.0: 首个可安装版本。Rust 重写主体落地：SQLite 迁移、会话鉴权、站点/分类/统计接口与 "
    "Svelte 5 前端；首启预置 6 个默认分类，固定初始口令 admin/123456 并强制首次登录改密。",
]

UI_TITLE = "OneSite 导航"
UI_DESC = "建站托管 + 团队导航 + 管理后台"

# 桌面入口页：飞牛从应用目录 ui/index.html 打开桌面图标，缺它会打不开
UI_INDEX_HTML = """<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>__TITLE__</title>
<meta http-equiv="refresh" content="0; url=/">
<style>
html,body{height:100%;margin:0;background:#0f172a;color:#e2e8f0;
font:15px/1.7 -apple-system,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif}
.box{height:100%;display:flex;flex-direction:column;align-items:center;
justify-content:center;gap:10px;text-align:center;padding:24px}
.b{font-size:20px;font-weight:600}
a{color:#38bdf8;text-decoration:none;border:1px solid #38bdf8;
border-radius:8px;padding:8px 18px;margin-top:8px}
a:hover{background:#38bdf8;color:#0f172a}
</style>
</head>
<body>
<div class="box">
<div class="b">__TITLE__</div>
<div>__DESC__</div>
<a href="/">进入 OneSite</a>
</div>
</body>
</html>
"""

# 与 fnvault 同构：声明共享卷，应用设置页才会出现「授权目录」项
RESOURCE = json.dumps(
    {
        "data-share": {
            "shares": [
                {"name": "OneSite", "permission": {"rw": ["onesite"]}}
            ]
        },
    },
    ensure_ascii=False,
    indent=4,
) + "\n"

# fpk 顶层只允许这些条目（ui/ 与 config/ 的运行时副本走 app.tgz，顶层不再重复）
TOP_ITEMS = ("manifest", "ICON.PNG", "ICON_256.PNG", "app.tgz", "cmd", "config", "wizard")

CONFIG = """#!/bin/bash
# OneSite 运行参数（全部来自框架环境变量与「常规设置」，禁止硬编码卷号/绝对卷路径）
APPDEST="${TRIM_APPDEST:-$(cd "$(dirname "$0")/.." && pwd)}"
APP_HOME="${TRIM_PKGVAR:-${APPDEST}/var}"
APP_BIN="${APPDEST}/bin/onesite-server"
APP_PID_FILE="${APP_HOME}/onesite.pid"
LOG_DIR="${APP_HOME}/logs"
LOG_FILE="${LOG_DIR}/onesite.log"
ENV_FILE="${APP_HOME}/onesite.env"
SETTINGS_FILE="${APP_HOME}/onesite.settings"
APP_PORT="${TRIM_SERVICE_PORT:-8790}"
APP_BIND="${ONESITE_BIND:-0.0.0.0}"
# 共享目录由 config/resource 的 data-share 声明，框架通过 TRIM_DATA_SHARE_PATHS 下发；
# 应用设置页「授权目录」的结果经 TRIM_DATA_ACCESSIBLE_PATHS 下发（同 fnvault 口径）
DATA_SHARE_PATHS="${TRIM_DATA_SHARE_PATHS:-}"
DATA_ACCESSIBLE_PATHS="${TRIM_DATA_ACCESSIBLE_PATHS:-}"
# 共享目录根（形如 /vol1/@appshare/OneSite）：站点与压缩包默认落在这里，
# 这样飞牛「我的应用数据/OneSite」里能直接看到；框架未下发时留空退回私有目录。
DATA_SHARE_ROOT="${DATA_SHARE_PATHS%%:*}"
SVC_QUIET=""

# 读取「常规设置」保存项：文件不存在或无该项时返回空串（空值表示沿用应用默认值）
settings_get() {
    [ -r "${SETTINGS_FILE}" ] || return 0
    sed -n "s/^$1=//p" "${SETTINGS_FILE}" 2>/dev/null | tail -n 1
}

# 常规设置项；环境变量优先于设置文件，便于临时覆盖
ONESITE_SITES_DIR="${ONESITE_SITES_DIR:-$(settings_get ONESITE_SITES_DIR)}"
ONESITE_ZIPS_DIR="${ONESITE_ZIPS_DIR:-$(settings_get ONESITE_ZIPS_DIR)}"
# 两项都留空时，站点与原始压缩包默认留在共享目录「我的应用数据/OneSite」下，
# 与后台「设置 - 站点托管 - 站点数据目录」保持一致
if [ -z "${ONESITE_SITES_DIR}" ] && [ -n "${DATA_SHARE_ROOT}" ]; then
    ONESITE_SITES_DIR="${DATA_SHARE_ROOT}/sites"
fi
if [ -z "${ONESITE_ZIPS_DIR}" ] && [ -n "${DATA_SHARE_ROOT}" ]; then
    ONESITE_ZIPS_DIR="${DATA_SHARE_ROOT}/zips"
fi
ONESITE_SESSION_TTL_HOURS="${ONESITE_SESSION_TTL_HOURS:-$(settings_get ONESITE_SESSION_TTL_HOURS)}"
ONESITE_TRUST_PROXY_HEADERS="${ONESITE_TRUST_PROXY_HEADERS:-$(settings_get ONESITE_TRUST_PROXY_HEADERS)}"
ONESITE_COOKIE_SECURE="${ONESITE_COOKIE_SECURE:-$(settings_get ONESITE_COOKIE_SECURE)}"
ONESITE_LOG_LEVEL="${ONESITE_LOG_LEVEL:-$(settings_get ONESITE_LOG_LEVEL)}"
export ONESITE_SITES_DIR ONESITE_ZIPS_DIR ONESITE_SESSION_TTL_HOURS
export ONESITE_TRUST_PROXY_HEADERS ONESITE_COOKIE_SECURE ONESITE_LOG_LEVEL
"""

SERVICE = """#!/bin/bash

process_status() {
    [ -r "${APP_PID_FILE}" ] || return 1
    pid=$(cat "${APP_PID_FILE}" 2>/dev/null | tr -d '[:space:]')
    [ -n "${pid}" ] || return 1
    kill -0 "${pid}" 2>/dev/null || return 1
    return 0
}

start_app() {
    check_layout
    if process_status; then
        print_log "onesite already running (pid=$(cat "${APP_PID_FILE}"))"
        return 0
    fi
    rm -f "${APP_PID_FILE}"
    if [ ! -x "${APP_BIN}" ]; then
        print_log "error: application binary not executable: ${APP_BIN}"
        return 1
    fi
    rotate_log "${LOG_FILE}"
    cd "${APP_HOME}" || return 1
    export ONESITE_HOME="${APP_HOME}"
    export ONESITE_PORT="${APP_PORT}"
    export ONESITE_BIND="${APP_BIND}"
    # 常规设置里的日志级别映射到 RUST_LOG；未设置时保持默认 info
    if [ -n "${ONESITE_LOG_LEVEL}" ]; then
        export RUST_LOG="onesite_server=${ONESITE_LOG_LEVEL},onesite_core=${ONESITE_LOG_LEVEL}"
    fi
    export RUST_LOG="${RUST_LOG:-info}"
    if [ -n "${DATA_SHARE_PATHS}" ]; then
        export TRIM_DATA_SHARE_PATHS="${DATA_SHARE_PATHS}"
    fi
    if [ -n "${DATA_ACCESSIBLE_PATHS}" ]; then
        export TRIM_DATA_ACCESSIBLE_PATHS="${DATA_ACCESSIBLE_PATHS}"
    fi
    nohup "${APP_BIN}" >>"${LOG_FILE}" 2>&1 &
    pid=$!
    echo "${pid}" >"${APP_PID_FILE}"
    i=0
    while [ "${i}" -lt 20 ]; do
        sleep 1
        kill -0 "${pid}" 2>/dev/null || break
        i=$((i + 1))
    done
    if process_status; then
        print_log "onesite started port=${APP_PORT} pid=${pid} home=${APP_HOME}"
        return 0
    fi
    print_log "onesite failed to start, see ${LOG_FILE}"
    rm -f "${APP_PID_FILE}"
    return 1
}

stop_app() {
    if ! process_status; then
        rm -f "${APP_PID_FILE}"
        print_log "onesite not running"
        return 0
    fi
    pid=$(cat "${APP_PID_FILE}" 2>/dev/null | tr -d '[:space:]')
    kill "${pid}" 2>/dev/null
    i=0
    while [ "${i}" -lt 15 ]; do
        kill -0 "${pid}" 2>/dev/null || break
        sleep 1
        i=$((i + 1))
    done
    if kill -0 "${pid}" 2>/dev/null; then
        kill -9 "${pid}" 2>/dev/null || true
    fi
    rm -f "${APP_PID_FILE}"
    print_log "onesite stopped (pid=${pid})"
    return 0
}

status_app() {
    if process_status; then
        print_log "onesite running (pid=$(cat "${APP_PID_FILE}"))"
        return 0
    fi
    print_log "onesite stopped"
    return 3
}

start_all() { start_app; }
stop_all() { stop_app; }
status_all() { status_app; }
"""

PACKAGE = """#!/bin/bash
. "$(dirname "$0")/config"
. "$(dirname "$0")/common"

ensure_layout() {
    mkdir -p "${APP_HOME}" "${LOG_DIR}" "${APP_HOME}/data" "${APP_HOME}/data/icons" 2>/dev/null || true
    mkdir -p "${APP_HOME}/sites" "${APP_HOME}/zips" "${APP_HOME}/tmp-unzip" 2>/dev/null || true
    chmod 700 "${APP_HOME}" "${LOG_DIR}" "${APP_HOME}/data" 2>/dev/null || true
    if [ ! -f "${ENV_FILE}" ]; then
        {
            echo "# OneSite 运行参数，修改后重启应用生效"
            echo "# ONESITE_BIND 监听地址，默认 0.0.0.0；RUST_LOG 日志级别，默认 info"
            echo "ONESITE_BIND=${APP_BIND}"
        } >"${ENV_FILE}"
    fi
    chmod 600 "${ENV_FILE}" 2>/dev/null || true
    # 「常规设置」持久化文件：只记录用户在应用中心里改过的项
    if [ ! -f "${SETTINGS_FILE}" ]; then
        : > "${SETTINGS_FILE}"
    fi
    chmod 600 "${SETTINGS_FILE}" 2>/dev/null || true
}

# 写入或替换单个设置项（每行 key=value）
settings_write() {
    mkdir -p "${APP_HOME}" 2>/dev/null || true
    tmp="${SETTINGS_FILE}.tmp.$$"
    if [ -r "${SETTINGS_FILE}" ]; then
        grep -v "^$1=" "${SETTINGS_FILE}" > "${tmp}" 2>/dev/null || : > "${tmp}"
    else
        : > "${tmp}"
    fi
    printf '%s=%s\\n' "$1" "$2" >> "${tmp}"
    chmod 600 "${tmp}" 2>/dev/null || true
    mv "${tmp}" "${SETTINGS_FILE}"
}

# 目录类设置：留空表示沿用默认值；非空必须是绝对路径且可创建
apply_dir_setting() {
    key="$1"
    value="$2"
    label="$3"
    [ -n "${value}" ] || return 0
    case "${value}" in
        /*) ;;
        *)
            print_log "error: ${label}必须是绝对路径（如 /vol2/@appshare/OneSite/sites），当前值: ${value}"
            return 1
            ;;
    esac
    if ! mkdir -p "${value}" 2>/dev/null; then
        print_log "error: ${label}无法创建或不可写: ${value}"
        return 1
    fi
    settings_write "${key}" "${value}"
    print_log "${label}: ${value}"
    return 0
}

# 把应用中心「常规设置」提交的 wizard_* 变量写入设置文件；空值表示保持原有设置
apply_settings() {
    rc=0
    apply_dir_setting ONESITE_SITES_DIR "${wizard_sites_dir:-}" "站点目录" || rc=1
    apply_dir_setting ONESITE_ZIPS_DIR "${wizard_zips_dir:-}" "压缩包目录" || rc=1
    if [ -n "${wizard_session_ttl_hours:-}" ]; then
        case "${wizard_session_ttl_hours}" in
            *[!0-9]*)
                print_log "error: 登录有效期必须是整数小时，当前值: ${wizard_session_ttl_hours}"
                rc=1
                ;;
            *)
                settings_write ONESITE_SESSION_TTL_HOURS "${wizard_session_ttl_hours}"
                print_log "登录有效期: ${wizard_session_ttl_hours} 小时"
                ;;
        esac
    fi
    for item in trust_proxy_headers cookie_secure log_level; do
        eval "value=\\${wizard_${item}:-}"
        [ -n "${value}" ] || continue
        case "${item}" in
            trust_proxy_headers) key=ONESITE_TRUST_PROXY_HEADERS ;;
            cookie_secure) key=ONESITE_COOKIE_SECURE ;;
            *) key=ONESITE_LOG_LEVEL ;;
        esac
        settings_write "${key}" "${value}"
        print_log "${key}: ${value}"
    done
    return ${rc}
}

report_dirs() {
    if [ -n "${DATA_SHARE_PATHS}" ]; then
        print_log "share root from TRIM_DATA_SHARE_PATHS=${DATA_SHARE_PATHS}"
    else
        print_log "share root not provided by framework, fallback to app data dir"
    fi
    print_log "app data dir: ${APP_HOME}"
    print_log "binary:       ${APP_BIN}"
    print_log "portal:       http://<nas-ip>:${APP_PORT}/"
    print_log "admin:        http://<nas-ip>:${APP_PORT}/admin"
    print_log "默认账号 admin / 默认口令 123456，首次登录后必须先修改口令"
}

install_init() {
    step_log "install_init"
    ensure_layout
}

install_callback() {
    step_log "install_callback"
    ensure_layout
    report_dirs
}

upgrade_init() {
    step_log "upgrade_init"
    stop_all >/dev/null 2>&1 || true
}

upgrade_callback() {
    step_log "upgrade_callback"
    ensure_layout
    report_dirs
    print_log "2.x 数据（data/db.json）将在首次启动时自动迁移，备份为 db.json.bak-<时间戳>"
}

uninstall_init() {
    step_log "uninstall_init"
    stop_all >/dev/null 2>&1 || true
}

uninstall_callback() {
    step_log "uninstall_callback"
    stop_all >/dev/null 2>&1 || true
    if [ "${wizard_delete_data:-false}" = "true" ]; then
        if [ -n "${APP_HOME}" ] && [ -d "${APP_HOME}" ]; then
            rm -rf "${APP_HOME}"
            print_log "application data removed: ${APP_HOME}"
        fi
        if [ -n "${DATA_SHARE_PATHS}" ]; then
            for d in $(echo "${DATA_SHARE_PATHS}" | tr ':' ' '); do
                if [ -n "${d}" ] && [ -d "${d}" ]; then
                    rm -rf "${d}"
                    print_log "shared data removed: ${d}"
                fi
            done
        fi
    fi
}
"""


CONFIG_INIT = """#!/bin/bash
# 「常规设置」变更前回调：只准备目录、记录日志，不改动任何用户数据
DIR="$(cd "$(dirname "$0")" && pwd)"
. "${DIR}/config"
. "${DIR}/common"

step_log "config_init"
mkdir -p "${APP_HOME}" "${LOG_DIR}" 2>/dev/null || true
print_log "常规设置即将变更，准备应用目录"
exit 0
"""

CONFIG_CALLBACK = """#!/bin/bash
# 「常规设置」变更后回调：把表单值写入设置文件，并重启服务使其生效
DIR="$(cd "$(dirname "$0")" && pwd)"
. "${DIR}/config"
. "${DIR}/common"
. "${DIR}/package"

step_log "config_callback"
ensure_layout
if apply_settings; then
    print_log "常规设置已保存: ${SETTINGS_FILE}"
else
    print_log "部分设置项未保存（见上方提示），其余项已生效"
fi
# 目录与日志级别在进程启动时读取，必须重启服务才会生效
"${DIR}/main" restart
rc=$?
print_log "服务重启完成 rc=${rc}"
exit 0
"""

WIZARD_CONFIG = [
    {
        "stepTitle": "常规设置",
        "items": [
            {
                "type": "tips",
                "helpText": "保存后会自动重启 OneSite 使设置生效。目录类设置留空表示沿用当前值；填写时必须是绝对路径（如 /vol2/@appshare/OneSite/sites），目录不存在会自动创建。登录有效期单位小时，默认 24。反向代理与 HTTPS 两项请按实际部署方式选择：由 nginx / 反代转发访问时开启信任代理头；通过 https 访问时开启 Cookie 仅 HTTPS 传输。",
            },
            {
                "type": "text",
                "field": "wizard_sites_dir",
                "label": "站点目录（绝对路径，留空沿用当前）",
                "initValue": "",
            },
            {
                "type": "text",
                "field": "wizard_zips_dir",
                "label": "压缩包目录（绝对路径，留空沿用当前）",
                "initValue": "",
            },
            {
                "type": "text",
                "field": "wizard_session_ttl_hours",
                "label": "登录有效期（小时，留空沿用当前）",
                "initValue": "",
            },
            {
                "type": "radio",
                "field": "wizard_trust_proxy_headers",
                "label": "信任反向代理头（X-Forwarded-For / X-Forwarded-Proto）",
                "initValue": "",
                "options": [
                    {"label": "保持不变", "value": ""},
                    {"label": "开启：由反向代理转发访问", "value": "true"},
                    {"label": "关闭：直接访问 8790 端口", "value": "false"},
                ],
            },
            {
                "type": "radio",
                "field": "wizard_cookie_secure",
                "label": "登录 Cookie 仅在 HTTPS 下传输",
                "initValue": "",
                "options": [
                    {"label": "保持不变", "value": ""},
                    {"label": "开启：通过 HTTPS 访问", "value": "true"},
                    {"label": "关闭：HTTP 直连访问", "value": "false"},
                ],
            },
            {
                "type": "radio",
                "field": "wizard_log_level",
                "label": "日志级别",
                "initValue": "",
                "options": [
                    {"label": "保持不变", "value": ""},
                    {"label": "info（默认）", "value": "info"},
                    {"label": "warn", "value": "warn"},
                    {"label": "error", "value": "error"},
                    {"label": "debug（排查问题用）", "value": "debug"},
                ],
            },
        ],
    },
]


WIZARD_INSTALL = [
    {
        "stepTitle": "安装说明",
        "items": [
            {
                "type": "tips",
                "helpText": (
                    "OneSite 用一个应用完成三件事：把静态站点压缩包一键建成可访问的网站、"
                    "为团队提供统一导航门户、为管理员提供后台管理。安装后可从飞牛桌面图标直接进入门户。"
                    "服务端口 8790，门户 http://<nas-ip>:8790/ ，管理后台 http://<nas-ip>:8790/admin 。"
                    "默认账号 admin，默认口令 123456，首次登录后必须先修改口令才能进入后台。"
                    "建站：把静态站点 zip 上传到后台，或放进压缩包目录，系统会自动扫描、解压并修正"
                    "资源引用路径后上线，带动画、多级目录、哈希路由的站点可直接使用。"
                    "导航门户支持搜索、分类、自定义图标与点击统计。"
                    "后台提供站点、分类、用户、常规设置与备份管理；数据库、图标与日志保存在应用数据目录，"
                    "卸载时默认保留。"
                    "安装完成后可在应用中心「常规设置」里调整站点目录、压缩包目录、登录有效期、"
                    "反向代理与 HTTPS 选项、日志级别，保存后自动重启应用生效。"
                    "建议可用内存 ≥ 256MB。"
                ),
            }
        ],
    }
]


def log(msg):
    print("[build_fpk] " + msg, flush=True)


def write_script(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)
    os.chmod(path, 0o755)


def copy_file(src, dst, mode=None):
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    shutil.copyfile(src, dst)
    if mode is not None:
        os.chmod(dst, mode)


def prepare_stage(version):
    """生成打包暂存目录：复用 2.x 模板的静态资源，重写 3.0 启动脚本。"""
    if not os.path.isdir(TEMPLATE):
        raise SystemExit("模板目录不存在: %s" % TEMPLATE)
    os.makedirs(STAGE, exist_ok=True)

    # 1) 静态资源直接取自模板（模板只读，不做任何修改）
    copy_file(os.path.join(TEMPLATE, "manifest"), os.path.join(STAGE, "manifest"), 0o644)
    for icon in ("ICON.PNG", "ICON_256.PNG"):
        copy_file(os.path.join(TEMPLATE, icon), os.path.join(STAGE, icon), 0o644)
    for sub in ("config", "wizard", "cmd"):
        src = os.path.join(TEMPLATE, sub)
        if os.path.isdir(src):
            shutil.copytree(src, os.path.join(STAGE, sub), dirs_exist_ok=True)

    # 2) 模板 fpk 目录里遗留的旧 jar / 旧 tgz 不参与新包：跳过即可（不复制、不删除）
    # 3) 3.0 启动脚本
    # 模板 common 里的 resolve_java_opts 在 3.0 已无意义，用空实现覆盖（不改模板文件）
    common_path = os.path.join(STAGE, "cmd", "common")
    with open(common_path, encoding="utf-8") as fh:
        common = fh.read()
    if "resolve_java_opts" in common:
        common = re.sub(r"\nresolve_java_opts\(\) \{.*?\n\}\n", "\n", common, flags=re.S)
        write_script(common_path, common)

    write_script(os.path.join(STAGE, "cmd", "config"), CONFIG)
    write_script(os.path.join(STAGE, "cmd", "config_init"), CONFIG_INIT)
    write_script(os.path.join(STAGE, "cmd", "config_callback"), CONFIG_CALLBACK)
    write_script(os.path.join(STAGE, "cmd", "service"), SERVICE)
    write_script(os.path.join(STAGE, "cmd", "package"), PACKAGE)
    write_script(
        os.path.join(STAGE, "wizard", "install"),
        json.dumps(WIZARD_INSTALL, ensure_ascii=False, indent=2) + "\n",
    )
    write_script(
        os.path.join(STAGE, "wizard", "config"),
        json.dumps(WIZARD_CONFIG, ensure_ascii=False, indent=2) + "\n",
    )

    # 4) 运行时 ui/：桌面图标与入口页，随 app.tgz 装到应用目录
    build_ui()

    # 5) 共享卷声明：应用设置页的「授权目录」依赖 data-share
    res_path = os.path.join(STAGE, "config", "resource")
    os.makedirs(os.path.dirname(res_path), exist_ok=True)
    with open(res_path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(RESOURCE)
    os.chmod(res_path, 0o644)
    return STAGE


def build_ui():
    """生成运行时 ui/：桌面图标读 ui/images，入口页读 ui/index.html。"""
    ui = os.path.join(STAGE, "_ui")
    img = os.path.join(ui, "images")
    os.makedirs(img, exist_ok=True)
    src_dir = os.path.join(TEMPLATE, "app", "ui", "images")
    copy_file(os.path.join(src_dir, "icon_64.png"), os.path.join(img, "icon_64.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "icon_256.png"), 0o644)
    # 飞牛按 icon_{0}.png 取图，另备 64/256 与 appname 命名的兜底文件名
    copy_file(os.path.join(src_dir, "icon_64.png"), os.path.join(img, "64.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "256.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "onesite.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "icon_onesite.png"), 0o644)

    html = UI_INDEX_HTML.replace("__TITLE__", UI_TITLE).replace("__DESC__", UI_DESC)
    with open(os.path.join(ui, "index.html"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write(html)

    cfg_src = os.path.join(TEMPLATE, "app", "ui", "config")
    data = json.load(open(cfg_src, encoding="utf-8")) if os.path.isfile(cfg_src) else {".url": {}}
    app = data.setdefault(".url", {}).setdefault(DESKTOP_APP, {})
    app["title"] = UI_TITLE
    app["icon"] = "images/icon_{0}.png"
    app["type"] = "url"
    app["protocol"] = "http"
    app["port"] = "8790"
    app["url"] = "/"
    # 对齐 fnvault 的 .url 键集（title/icon/type/protocol/port/url/allUsers），不写额外字段
    app.pop("desc", None)
    with open(os.path.join(ui, "config"), "w", encoding="utf-8", newline="\n") as fh:
        json.dump(data, fh, ensure_ascii=False, indent=4)
        fh.write("\n")
    return ui


def _tar_mode(arcname):
    """目录 755、cmd/ 与 bin/ 下脚本 755、其余 644，统一 root:root。"""
    return 0o755 if arcname.startswith(("cmd/", "bin/")) else 0o644


def _tar_dir(tar, arcname):
    info = tarfile.TarInfo(arcname)
    info.type = tarfile.DIRTYPE
    info.mode = 0o755
    info.mtime = MTIME
    info.uid = info.gid = 0
    info.uname = info.gname = "root"
    tar.addfile(info)


def _tar_add(tar, fs_path, arcname):
    """按 fnvault 归档风格递归写入，不用 tarfile 的 filter（会复用 TarInfo 导致成员名错位）。"""
    if os.path.isdir(fs_path):
        _tar_dir(tar, arcname)
        for name in sorted(os.listdir(fs_path)):
            _tar_add(tar, os.path.join(fs_path, name), arcname + "/" + name)
        return
    info = tarfile.TarInfo(arcname)
    info.size = os.path.getsize(fs_path)
    info.mode = _tar_mode(arcname)
    info.mtime = MTIME
    info.uid = info.gid = 0
    info.uname = info.gname = "root"
    with open(fs_path, "rb") as fh:
        tar.addfile(info, fh)


def build_app_tgz(bin_path):
    target = os.path.join(STAGE, "app.tgz")
    with tarfile.open(target, "w:gz", compresslevel=9) as tar:
        # bin/onesite-server：单二进制，无外部运行时依赖
        _tar_dir(tar, "bin")
        _tar_add(tar, bin_path, "bin/onesite-server")
        # ui/：桌面图标与入口页必须随程序归档装到应用目录，只放 fpk 顶层不会安装
        _tar_add(tar, os.path.join(STAGE, "_ui"), "ui")
    return target


def md5_of(path):
    h = hashlib.md5()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 256), b""):
            h.update(chunk)
    return h.hexdigest()


def manifest_fields(version, checksum):
    """飞牛标准键集（对齐 fnvault 的 fnos/manifest 形态）：值不加引号，
    checksum 固定为最后一行；disable_authorization_path=false 才会出现「授权目录」。"""
    return [
        ("appname", "onesite"),
        ("version", version),
        ("display_name", UI_TITLE),
        ("desc", MANIFEST_DESC),
        ("source", "thirdparty"),
        ("platform", "x86"),
        ("os_min_version", "1.1.8"),
        ("maintainer", "ike"),
        ("maintainer_url", "https://github.com/kitblue"),
        ("distributor", "ike"),
        ("distributor_url", "https://github.com/kitblue"),
        ("install_type", "root"),
        ("ctl_stop", "true"),
        ("checkport", "true"),
        ("service_port", "8790"),
        ("disable_authorization_path", "false"),
        ("desktop_uidir", "ui"),
        ("desktop_applaunchname", DESKTOP_APP),
    ]


def update_manifest(version, checksum):
    """按 `key<pad>= value` 写盘；changelog 每版本一行，checksum 必须是最后一行。"""
    path = os.path.join(STAGE, "manifest")
    width = max(len(k) for k, _ in manifest_fields(version, checksum)) + 1
    lines = ["%s= %s" % (k.ljust(width), v) for k, v in manifest_fields(version, checksum)]
    for text in MANIFEST_CHANGELOGS:
        lines.append("%s= %s" % ("changelog".ljust(width), text))
    lines.append("%s= %s" % ("checksum".ljust(width), checksum))
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("\n".join(lines) + "\n")


def parse_manifest(text):
    kv = {}
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, value = line.split("=", 1)
        kv[key.strip()] = value.strip()
    return kv


def validate_manifest(kv, ui_config):
    errs = []
    for key in ("appname", "version", "display_name", "desc", "source", "platform",
                "service_port", "desktop_uidir", "desktop_applaunchname", "checksum"):
        if not kv.get(key):
            errs.append("manifest 缺少必填字段：%s" % key)
    if kv.get("source") != "thirdparty":
        errs.append("manifest source 必须为 thirdparty，当前为 %r" % kv.get("source"))
    if kv.get("platform") not in ("x86", "arm", "all"):
        errs.append("manifest platform 只能取 x86 / arm / all，当前为 %r" % kv.get("platform"))
    if kv.get("install_type", "") not in ("", "root"):
        errs.append("manifest install_type 只能为空或 root，当前为 %r" % kv.get("install_type"))
    if not kv.get("service_port", "").isdigit():
        errs.append("manifest service_port 必须是数字，当前为 %r" % kv.get("service_port"))
    if any(ch in "\n\r" for ch in kv.get("desc", "")):
        errs.append("manifest desc 不能换行")
    launch = kv.get("desktop_applaunchname", "")
    if launch and launch not in json.dumps(ui_config):
        errs.append("desktop_applaunchname=%s 在 ui/config 的 .url 中不存在" % launch)
    for key, value in kv.items():
        if value.startswith('"') or value.endswith('"'):
            errs.append("manifest 字段 %s 的值带了引号，飞牛会按字面解析" % key)
    if errs:
        raise SystemExit("manifest 校验失败：\n  - " + "\n  - ".join(errs))


def self_check(fpk, app_tgz, checksum):
    """产物自检：checksum、顶层白名单、cmd 可执行位、ui/ 已进 app.tgz。"""
    members = []
    with tarfile.open(fpk) as tar:
        members = [m.name for m in tar.getmembers()]
        kv = parse_manifest(tar.extractfile("manifest").read().decode("utf-8"))
        if kv.get("checksum") != checksum:
            raise SystemExit("自检失败：manifest checksum 与 app.tgz md5 不一致")
        top = {m.split("/")[0] for m in members}
        extra = top - set(TOP_ITEMS)
        if extra:
            raise SystemExit("自检失败：fpk 顶层出现白名单外成员 %s" % sorted(extra))
        for name in ("cmd/config", "cmd/service", "cmd/package", "cmd/main"):
            info = tar.getmember(name)
            if not info.mode & 0o111:
                raise SystemExit("自检失败：%s 缺少可执行位" % name)
        if any(m.startswith("ui/") for m in members):
            raise SystemExit("自检失败：fpk 顶层不应再放 ui/，请确认 ui 只走 app.tgz")
    with tarfile.open(fileobj=io.BytesIO(app_tgz)) as tar:
        names = [m.name for m in tar.getmembers()]
        for need in ("bin/onesite-server", "ui/config", "ui/index.html"):
            if need not in names:
                raise SystemExit("自检失败：app.tgz 缺少 %s（桌面图标与入口页依赖它）" % need)
        if not any(n.startswith("ui/images/icon_") for n in names):
            raise SystemExit("自检失败：app.tgz 缺少 ui/images/icon_*.png")
    log("自检通过：checksum 一致、顶层 %d 项、app.tgz 含 ui/" % len(set(m.split('/')[0] for m in members)))


def build_fpk(version):
    os.makedirs(DIST, exist_ok=True)
    fpk = os.path.join(DIST, "onesite-%s.fpk" % version)
    with tarfile.open(fpk, "w:gz", compresslevel=9) as tar:
        for name in TOP_ITEMS:
            src = os.path.join(STAGE, name)
            if not os.path.exists(src):
                raise SystemExit("fpk 缺少顶层成员: %s" % name)
            _tar_add(tar, src, name)
    return fpk


def main(argv=None):
    ap = argparse.ArgumentParser(description="打包 OneSite 3.0 fpk")
    ap.add_argument("--version", default="0.1.0", help="包版本号，默认 0.1.0")
    ap.add_argument("--bin", default=DEFAULT_BIN, help="musl 静态二进制路径")
    args = ap.parse_args(argv)

    bin_path = os.path.abspath(os.path.expanduser(args.bin))
    if not os.path.isfile(bin_path):
        raise SystemExit("二进制不存在: %s" % bin_path)
    with open(bin_path, "rb") as fh:
        head = fh.read(4)
    if head != b"\x7fELF":
        raise SystemExit("不是 Linux ELF 文件（需 musl 交叉编译产物）: %s" % bin_path)

    log("binary: %s (%.2f MB)" % (bin_path, os.path.getsize(bin_path) / 1048576.0))
    prepare_stage(args.version)
    app_tgz = build_app_tgz(bin_path)
    checksum = md5_of(app_tgz)
    update_manifest(args.version, checksum)
    log("app.tgz md5=%s size=%.2f MB" % (checksum, os.path.getsize(app_tgz) / 1048576.0))

    with open(os.path.join(STAGE, "manifest"), encoding="utf-8") as fh:
        kv = parse_manifest(fh.read())
    with open(os.path.join(STAGE, "_ui", "config"), encoding="utf-8") as fh:
        ui_config = json.load(fh)
    validate_manifest(kv, ui_config)

    fpk = build_fpk(args.version)
    size = os.path.getsize(fpk)
    log("fpk: %s (%.2f MB)" % (fpk, size / 1048576.0))
    if size > MAX_FPK_BYTES:
        raise SystemExit("fpk 体积超出 8MB 上限: %d bytes" % size)
    self_check(fpk, open(app_tgz, "rb").read(), checksum)
    log("done")
    return 0


if __name__ == "__main__":
    sys.exit(main())
