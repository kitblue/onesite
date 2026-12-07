#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""OneSite fpk 打包脚本（单二进制，无外部运行时依赖）。

用法：
    python tools/build_fpk.py                        # 产物 dist/onesite-<version>-x86.fpk
    python tools/build_fpk.py --version 3.0.1
    python tools/build_fpk.py --arch arm             # 产物 dist/onesite-<version>-arm.fpk
    python tools/build_fpk.py --bin <onesite-server 路径>

要点：
    * --arch 同时决定二进制来源（x86 / arm 的 musl 产物）、manifest 的 platform
      与包名后缀，构建前需分别交叉编译两个架构，不能复用改名；
    * 只读复用项目内 fnos/ 骨架（manifest / ICON / ui / config / wizard / cmd），
      不修改模板本身；
    * cmd/config、cmd/service、cmd/package、cmd/config_init、cmd/config_callback、
      wizard/{install,config} 由本脚本重写；
    * app.tgz 内放 bin/onesite-server 与 ui/（config + index.html + images），
      与 fnvault 一致：桌面图标由应用目录下的 ui/images 渲染，只放 fpk 顶层不会安装；
    * manifest 整份由本脚本重写（不继承模板旧文案）：version / checksum / desc /
      changelog / os_min_version / disable_authorization_path 全部显式声明，
      统一网关入口：ui/config 声明 gatewayPrefix=/app/onesite + gatewaySocket，
      manifest 不声明 service_port，访问地址不带额外端口；
      desktop_uidir=ui + desktop_applaunchname=onesite.Application。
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
TEMPLATE = os.path.join(PROJ, "fnos")
STAGE = os.path.join(PROJ, "build", "fpk")
DIST = os.path.join(PROJ, "dist")
TARGET_BINS = {
    "x86": os.path.expanduser(
        "~/.cargo-target/onesite-v3/x86_64-unknown-linux-musl/release/onesite-server"
    ),
    "arm": os.path.expanduser(
        "~/.cargo-target/onesite-v3/aarch64-unknown-linux-musl/release/onesite-server"
    ),
}
DEFAULT_ARCH = "x86"
DEFAULT_BIN = TARGET_BINS[DEFAULT_ARCH]
MTIME = 1700000000
MAX_FPK_BYTES = 8 * 1024 * 1024
DEFAULT_VERSION = "3.0.0"
DESKTOP_APP = "onesite.Application"
# 统一网关入口：桌面图标与所有页面地址都挂在 /app/onesite 下，不额外占用端口。
GATEWAY_PREFIX = "/app/onesite"
# gatewaySocket 只写 socket 文件名，实际路径由 cmd/config 里的 ${APPDEST}/xxx.sock 决定。
GATEWAY_SOCKET_NAME = "onesite.sock"
# 统一网关能力依赖较新的系统版本；低于该版本的应用中心不会转发 /app/* 请求。
OS_MIN_VERSION = "1.1.3100"

# 应用中心列表与桌面图标共用的对外介绍：只讲功能，不描述实现方式。
MANIFEST_DESC = (
    "上传压缩包即可自动建站上线，自动改写包内资源引用，静态站、SPA、Vue/React 产物与 H5 游戏"
    "都能直接运行，上传上限可在设置中调整；站点建好自动进入导航门户，支持搜索、分类、图标与"
    "点击统计；后台可看站点技术信息、管理分类与用户、调整常规设置、查看存储路径；支持飞牛"
    "桌面图标一键进入，访问走飞牛统一网关 /app/onesite，不额外占用端口。默认账号 admin，"
    "默认口令 onesite666，首次登录需修改口令。"
)

# 安装/升级界面不再展示「更新详情」：manifest 不写 changelog 行。
# 历史更新说明只保留在仓库根的 CHANGELOG.md 里，应用中心不再按版本列出。
MANIFEST_CHANGELOGS: list[str] = []

UI_TITLE = "OneSite 导航"
UI_DESC = "建站托管 + 团队导航 + 管理后台"

# 桌面入口页：飞牛从应用目录 ui/index.html 打开桌面图标，缺它会打不开
UI_INDEX_HTML = """<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>__TITLE__</title>
<meta http-equiv="refresh" content="0; url=__PREFIX__/">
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
<a href="__PREFIX__/">进入 OneSite</a>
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
# OneSite 运行参数：只保留启动必需品与框架下发变量。
# 站点目录、上传上限、登录有效期、反代/HTTPS、日志文件上限一律在 OneSite 后台「设置」里维护，
# 应用中心不再提供这些配置项，也不再往应用数据目录写设置文件。
APPDEST="${TRIM_APPDEST:-$(cd "$(dirname "$0")/.." && pwd)}"
APP_HOME="${TRIM_PKGVAR:-${APPDEST}/var}"
APP_BIN="${APPDEST}/bin/onesite-server"
APP_PID_FILE="${APP_HOME}/onesite.pid"
LOG_DIR="${APP_HOME}/logs"
LOG_FILE="${LOG_DIR}/onesite.log"
ENV_FILE="${APP_HOME}/onesite.env"
# 统一网关：飞牛桌面入口以 /app/onesite 暴露应用，请求经 unix socket 转给本进程，
# 因此正常部署不额外占用端口（manifest 也不再声明 service_port）。
GATEWAY_PREFIX="/app/onesite"
GATEWAY_SOCKET="${APPDEST}/onesite.sock"
# 仅本机调试需要同时开 HTTP 端口时使用；网关模式下默认不监听 TCP。
APP_PORT="${TRIM_SERVICE_PORT:-8790}"
APP_BIND="${ONESITE_BIND:-127.0.0.1}"
# 共享目录由 config/resource 的 data-share 声明，框架通过 TRIM_DATA_SHARE_PATHS 下发；
# 应用设置页「授权目录」的结果经 TRIM_DATA_ACCESSIBLE_PATHS 下发（同 fnvault 口径）
DATA_SHARE_PATHS="${TRIM_DATA_SHARE_PATHS:-}"
DATA_ACCESSIBLE_PATHS="${TRIM_DATA_ACCESSIBLE_PATHS:-}"
# 共享目录根（形如 /vol1/@appshare/OneSite）：后台默认数据目录即 ${APPSHARE}
DATA_SHARE_ROOT="${DATA_SHARE_PATHS%%:*}"
SVC_QUIET=""
# 仅保留排查用途：临时调日志级别可在启动环境里给 ONESITE_LOG_LEVEL
ONESITE_LOG_LEVEL="${ONESITE_LOG_LEVEL:-}"
export ONESITE_LOG_LEVEL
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
    # 网关入口：把 socket 路径与前缀交给服务端，服务端据此监听 unix socket 并加 URL 前缀。
    # 上一次异常退出可能残留 socket 文件，先清掉，否则 bind 会失败。
    rm -f "${GATEWAY_SOCKET}"
    export FNNAS_GATEWAY_SOCKET="${GATEWAY_SOCKET}"
    export FNNAS_GATEWAY_PREFIX="${GATEWAY_PREFIX}"
    # 日志级别不再由应用中心配置；仅在排查时通过启动环境给 ONESITE_LOG_LEVEL 覆盖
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
        print_log "onesite started gateway=${GATEWAY_PREFIX} socket=${GATEWAY_SOCKET} pid=${pid} home=${APP_HOME}"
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
    rm -f "${GATEWAY_SOCKET}"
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
    chmod 700 "${APP_HOME}" "${LOG_DIR}" "${APP_HOME}/data" 2>/dev/null || true
    if [ ! -f "${ENV_FILE}" ]; then
        {
            echo "# OneSite 运行参数，修改后重启应用生效"
            echo "# ONESITE_BIND 监听地址，默认 0.0.0.0；ONESITE_LOG_LEVEL 临时调日志级别"
            echo "ONESITE_BIND=${APP_BIND}"
        } >"${ENV_FILE}"
    fi
    chmod 600 "${ENV_FILE}" 2>/dev/null || true
}

report_dirs() {
    if [ -n "${DATA_SHARE_PATHS}" ]; then
        print_log "share root from TRIM_DATA_SHARE_PATHS=${DATA_SHARE_PATHS}"
    else
        print_log "share root not provided by framework, fallback to app data dir"
    fi
    print_log "app data dir: ${APP_HOME}"
    print_log "binary:       ${APP_BIN}"
    print_log "portal:       <nas-ip>/app/onesite  (飞牛统一网关，无需端口)"
    print_log "admin:        <nas-ip>/app/onesite/admin"
    print_log "站点目录、上传上限、登录有效期、反代/HTTPS、日志文件上限统一在后台「设置」里改，不写入应用中心属性设置"
    print_log "默认账号 admin / 默认口令 onesite666，首次登录后必须先修改口令"
}

# 忘记后台口令时的找回通道：只有安装/升级向导里明确勾选才会执行，
# 后台不提供任何未鉴权的重置入口。重置失败不阻断安装或升级。
maybe_reset_password() {
    if [ "${wizard_reset_password:-false}" != "true" ]; then
        print_log "管理员账号保持现状：未勾选恢复默认密码"
        return 0
    fi
    if [ ! -x "${APP_BIN}" ]; then
        print_log "跳过恢复默认密码：找不到可执行文件 ${APP_BIN}"
        return 0
    fi
    # 先停服务，避免重置会话时与运行中的进程抢写数据库
    stop_all >/dev/null 2>&1 || true
    new_password="${wizard_admin_password:-}"
    if [ -n "${new_password}" ]; then
        case "${new_password}" in
            *[[:space:]]*)
                print_log "自定义口令不能包含空白字符，改用默认口令 onesite666"
                new_password=""
                ;;
        esac
    fi
    if [ -n "${new_password}" ] && [ "${#new_password}" -lt 8 ]; then
        print_log "自定义口令少于 8 位，改用默认口令 onesite666"
        new_password=""
    fi
    reset_output=$(
        cd "${APP_HOME}" || exit 1
        export ONESITE_HOME="${APP_HOME}"
        export ONESITE_PORT="${APP_PORT}"
        export ONESITE_BIND="${APP_BIND}"
        if [ -n "${DATA_SHARE_PATHS}" ]; then
            export TRIM_DATA_SHARE_PATHS="${DATA_SHARE_PATHS}"
        fi
        if [ -n "${DATA_ACCESSIBLE_PATHS}" ]; then
            export TRIM_DATA_ACCESSIBLE_PATHS="${DATA_ACCESSIBLE_PATHS}"
        fi
        if [ -n "${new_password}" ]; then
            export ONESITE_INITIAL_PASSWORD="${new_password}"
        fi
        "${APP_BIN}" --reset-password 2>&1
    )
    reset_status=$?
    printf '%s\\n' "${reset_output}" | while IFS= read -r line; do
        if [ -n "${line}" ]; then
            print_log "reset-password: ${line}"
        fi
    done
    if [ "${reset_status}" -eq 0 ]; then
        print_log "口令已恢复为默认值：用固定账号 admin 与上面的口令登录后台，登录后必须立即修改口令"
    else
        print_log "恢复默认密码失败（退出码 ${reset_status}），安装/升级继续；也可手动执行 ${APP_BIN} --reset-password"
    fi
    return 0
}

install_init() {
    step_log "install_init"
    ensure_layout
}

install_callback() {
    step_log "install_callback"
    ensure_layout
    maybe_reset_password
    report_dirs
}

upgrade_init() {
    step_log "upgrade_init"
    stop_all >/dev/null 2>&1 || true
}

# 升级只替换程序本体：/vol<n>/@appcenter/onesite 整体换新，
# ${APPDATA}、${APPHOME} 与共享目录原样保留。这里刻意不做数据迁移、
# 不生成备份文件、不改写数据库，只确保目录存在并打印现状。
upgrade_callback() {
    step_log "upgrade_callback"
    ensure_layout
    maybe_reset_password
    report_dirs
    print_log "升级完成：数据库（data/onesite.db）与站点目录未做任何转换或备份"
    if [ -f "${APP_HOME}/onesite.settings" ]; then
        print_log "检测到旧版设置文件 ${APP_HOME}/onesite.settings：新版本已不再读取，可自行删除；若曾在那里改过站点目录，请在后台「设置」重新填写"
    fi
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
# 属性设置变更前回调：OneSite 不再暴露运行设置项，这里只记录日志，不动任何数据
DIR="$(cd "$(dirname "$0")" && pwd)"
. "${DIR}/config"
. "${DIR}/common"

step_log "config_init"
mkdir -p "${APP_HOME}" "${LOG_DIR}" 2>/dev/null || true
print_log "属性设置变更：运行参数统一由 OneSite 后台「设置」维护，本次不写入任何配置"
exit 0
"""

CONFIG_CALLBACK = """#!/bin/bash
# 属性设置变更后回调：不再写设置文件、不再重启服务。
# 后台设置改动由 OneSite 自身落库并即时生效，避免应用中心覆盖用户配置。
DIR="$(cd "$(dirname "$0")" && pwd)"
. "${DIR}/config"
. "${DIR}/common"

step_log "config_callback"
print_log "属性设置无运行参数可保存；请在 OneSite 后台「设置」里调整站点目录、上传与安全选项"
exit 0
"""


WIZARD_INSTALL = [
    {
        "stepTitle": "安装说明",
        "items": [
            {
                "type": "tips",
                "helpText": (
                    "OneSite 用一个应用完成三件事：把静态站点压缩包一键建成可访问的网站、"
                    "为团队提供统一导航门户、为管理员提供后台管理。安装后可从飞牛桌面图标直接进入门户。"
                    "访问走飞牛统一网关：门户 https://<飞牛地址>/app/onesite ，管理后台 "
                    "https://<飞牛地址>/app/onesite/admin ，不额外占用端口。"
                    "默认账号 admin，默认口令 onesite666，首次登录后必须先修改口令才能进入后台。"
                    "建站：把静态站点 zip 上传到后台，或放进压缩包目录，系统会自动扫描、解压并修正"
                    "资源引用路径后上线，带动画、多级目录、哈希路由的站点可直接使用。"
                    "导航门户支持搜索、分类、自定义图标与点击统计。"
                    "后台提供站点、分类、用户、设置与备份管理；数据库、图标与日志保存在应用数据目录，"
                    "卸载时默认保留。"
                    "站点目录、上传上限、登录有效期、反向代理与 HTTPS 等运行参数全部在 OneSite 后台"
                    "「设置」里调整，改完即时生效；应用中心只负责安装、升级与卸载，不再提供运行设置项。"
                    "升级只替换程序本体，数据库与站点目录原样保留，不做格式转换。"
                    "建议可用内存 ≥ 256MB。"
                ),
            }
        ],
    },
    {
        "stepTitle": "管理员密码",
        "items": [
            {
                "type": "tips",
                "helpText": (
                    "重装时若选择了保留数据目录，内置管理员 admin 及其口令会继续沿用。"
                    "忘记后台口令时，可在这里选择恢复默认密码：账号固定为 admin，口令回到 onesite666。"
                    "恢复会立刻让该账号的旧登录会话失效，登录后必须先改口令才能进后台；"
                    "只想沿用现有账号时保持默认选项即可。"
                ),
            },
            {
                "type": "radio",
                "field": "wizard_reset_password",
                "label": "是否恢复默认密码（忘记后台口令时使用，账号固定 admin）",
                "options": [
                    {
                        "label": "保持现状：沿用现有管理员账号与口令（推荐）",
                        "value": "false",
                    },
                    {"label": "恢复默认密码：账号固定 admin / 口令回到 onesite666", "value": "true"},
                ],
                "rules": [{"required": True, "message": "请选择如何处理管理员账号"}],
            },
        ],
    },
]

WIZARD_UPGRADE = [
    {
        "stepTitle": "升级说明",
        "items": [
            {
                "type": "tips",
                "helpText": (
                    "升级只替换程序本体：数据库、已部署站点、zip 包与图标全部原样保留，"
                    "不做格式转换，也不生成备份文件。"
                    "若已忘记后台口令，可在下一步选择恢复默认密码（账号固定 admin，口令回到 onesite666）；"
                    "不需要时保持默认选项即可，账号与口令不会有任何变化。"
                ),
            }
        ],
    },
    {
        "stepTitle": "管理员密码",
        "items": [
            {
                "type": "tips",
                "helpText": (
                    "仅在忘记后台口令时使用：恢复后内置账号 admin 的口令变回 onesite666，"
                    "原有登录会话立即失效，登录后必须先改口令才能进后台。"
                ),
            },
            {
                "type": "radio",
                "field": "wizard_reset_password",
                "label": "是否恢复默认密码（忘记后台口令时使用，账号固定 admin）",
                "options": [
                    {"label": "保持现状：不动管理员账号与口令（推荐）", "value": "false"},
                    {"label": "恢复默认密码：账号固定 admin / 口令回到 onesite666", "value": "true"},
                ],
                "rules": [{"required": True, "message": "请选择是否恢复默认密码"}],
            },
        ],
    },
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
    """生成打包暂存目录：复用 fnos/ 骨架的静态资源，重写 3.0 启动脚本。"""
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
    # 升级向导：只在框架支持 wizard/upgrade 时生效，用来提供「忘记口令」的找回入口。
    # 不支持的框架会忽略该文件，升级行为与之前一致。
    write_script(
        os.path.join(STAGE, "wizard", "upgrade"),
        json.dumps(WIZARD_UPGRADE, ensure_ascii=False, indent=2) + "\n",
    )
    # 不再生成 wizard/config：应用中心属性设置里不再出现运行参数项，
    # 站点目录、上传上限、登录有效期、反代/HTTPS 等全部移到 OneSite 后台「设置」。
    # 旧构建残留必须删掉，否则模板拷过来的历史文件会被打进包里。
    legacy_wizard_config = os.path.join(STAGE, "wizard", "config")
    if os.path.exists(legacy_wizard_config):
        os.remove(legacy_wizard_config)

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
    src_dir = os.path.join(TEMPLATE, "ui", "images")
    copy_file(os.path.join(src_dir, "icon_64.png"), os.path.join(img, "icon_64.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "icon_256.png"), 0o644)
    # 飞牛按 icon_{0}.png 取图，另备 64/256 与 appname 命名的兜底文件名
    copy_file(os.path.join(src_dir, "icon_64.png"), os.path.join(img, "64.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "256.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "onesite.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "icon_onesite.png"), 0o644)

    html = (
        UI_INDEX_HTML.replace("__TITLE__", UI_TITLE)
        .replace("__DESC__", UI_DESC)
        .replace("__PREFIX__", GATEWAY_PREFIX)
    )
    with open(os.path.join(ui, "index.html"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write(html)

    cfg_src = os.path.join(TEMPLATE, "ui", "config")
    data = json.load(open(cfg_src, encoding="utf-8")) if os.path.isfile(cfg_src) else {".url": {}}
    app = data.setdefault(".url", {}).setdefault(DESKTOP_APP, {})
    app["title"] = UI_TITLE
    app["icon"] = "images/icon_{0}.png"
    # 统一网关入口：桌面图标指向 /app/onesite，由飞牛把请求经 unix socket 转给应用，
    # 不写 port 字段，因此地址上没有额外端口；protocol 在网关模式下被忽略。
    app["type"] = "url"
    app["protocol"] = ""
    app.pop("port", None)
    app["url"] = GATEWAY_PREFIX
    app["gatewayPrefix"] = GATEWAY_PREFIX
    app["gatewaySocket"] = GATEWAY_SOCKET_NAME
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


def manifest_fields(version, checksum, platform=DEFAULT_ARCH):
    """飞牛标准键集（对齐 fnvault 的 fnos/manifest 形态）：值不加引号，
    checksum 固定为最后一行；disable_authorization_path=false 才会出现「授权目录」。
    platform 与本次打包的架构一致，不能把单架构二进制标成 all。"""
    return [
        ("appname", "onesite"),
        ("version", version),
        ("display_name", UI_TITLE),
        ("desc", MANIFEST_DESC),
        ("source", "thirdparty"),
        ("platform", platform),
        ("os_min_version", OS_MIN_VERSION),
        ("maintainer", "ike"),
        ("maintainer_url", "https://github.com/kitblue"),
        ("distributor", "ike"),
        ("distributor_url", "https://github.com/kitblue"),
        ("install_type", "root"),
        ("ctl_stop", "true"),
        # 统一网关模式下应用不监听固定端口，因此不声明 service_port、也不做端口检查。
        ("checkport", "false"),
        ("disable_authorization_path", "false"),
        ("desktop_uidir", "ui"),
        ("desktop_applaunchname", DESKTOP_APP),
    ]


def update_manifest(version, checksum, platform=DEFAULT_ARCH):
    """按 `key<pad>= value` 写盘；changelog 每版本一行，checksum 必须是最后一行。"""
    path = os.path.join(STAGE, "manifest")
    fields = manifest_fields(version, checksum, platform)
    width = max(len(k) for k, _ in fields) + 1
    lines = ["%s= %s" % (k.ljust(width), v) for k, v in fields]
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
                "desktop_uidir", "desktop_applaunchname", "checksum"):
        if not kv.get(key):
            errs.append("manifest 缺少必填字段：%s" % key)
    if kv.get("source") != "thirdparty":
        errs.append("manifest source 必须为 thirdparty，当前为 %r" % kv.get("source"))
    if kv.get("platform") not in ("x86", "arm", "all"):
        errs.append("manifest platform 只能取 x86 / arm / all，当前为 %r" % kv.get("platform"))
    if kv.get("install_type", "") not in ("", "root"):
        errs.append("manifest install_type 只能为空或 root，当前为 %r" % kv.get("install_type"))
    # 统一网关模式：不应再声明 service_port（声明了就会额外占用端口）。
    if kv.get("service_port"):
        errs.append("统一网关模式下不应声明 service_port，当前为 %r" % kv.get("service_port"))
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


def build_fpk(version, platform=DEFAULT_ARCH):
    os.makedirs(DIST, exist_ok=True)
    fpk = os.path.join(DIST, "onesite-%s-%s.fpk" % (version, platform))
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
    ap.add_argument(
        "--arch",
        choices=sorted(TARGET_BINS),
        default=DEFAULT_ARCH,
        help="目标架构，决定二进制来源、manifest platform 与包名后缀，默认 x86",
    )
    ap.add_argument("--bin", default="", help="musl 静态二进制路径，缺省按 --arch 推断")
    args = ap.parse_args(argv)

    bin_path = os.path.abspath(os.path.expanduser(args.bin or TARGET_BINS[args.arch]))
    if not os.path.isfile(bin_path):
        raise SystemExit("二进制不存在: %s" % bin_path)
    with open(bin_path, "rb") as fh:
        head = fh.read(4)
    if head != b"\x7fELF":
        raise SystemExit("不是 Linux ELF 文件（需 musl 交叉编译产物）: %s" % bin_path)

    log("binary: %s (%.2f MB) arch=%s" % (bin_path, os.path.getsize(bin_path) / 1048576.0, args.arch))
    prepare_stage(args.version)
    app_tgz = build_app_tgz(bin_path)
    checksum = md5_of(app_tgz)
    update_manifest(args.version, checksum, args.arch)
    log("app.tgz md5=%s size=%.2f MB" % (checksum, os.path.getsize(app_tgz) / 1048576.0))

    with open(os.path.join(STAGE, "manifest"), encoding="utf-8") as fh:
        kv = parse_manifest(fh.read())
    with open(os.path.join(STAGE, "_ui", "config"), encoding="utf-8") as fh:
        ui_config = json.load(fh)
    validate_manifest(kv, ui_config)
    if kv.get("platform") != args.arch:
        raise SystemExit("manifest platform=%r 与 --arch=%r 不一致" % (kv.get("platform"), args.arch))

    fpk = build_fpk(args.version, args.arch)
    size = os.path.getsize(fpk)
    log("fpk: %s (%.2f MB)" % (fpk, size / 1048576.0))
    if size > MAX_FPK_BYTES:
        raise SystemExit("fpk 体积超出 8MB 上限: %d bytes" % size)
    self_check(fpk, open(app_tgz, "rb").read(), checksum)
    log("done")
    return 0


if __name__ == "__main__":
    sys.exit(main())
