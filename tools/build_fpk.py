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
    * app.tgz 内只放 bin/onesite-server（前端资源已内嵌，运行时零磁盘依赖）；
    * manifest 的 version / checksum / desc / changelog 统一由本脚本写入：
      checksum 取 app.tgz 的 md5，service_port 保持 8790、native_app=true，
      desktop_uidir=ui + desktop_applaunchname=onesite.Application 保证桌面图标可点击进入。
"""
import argparse
import hashlib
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
    "上传静态站点压缩包即可自动建站上线，自动修正包内资源引用路径，"
    "兼容带动画、多级目录、哈希路由的复杂站点；内置团队导航门户，支持搜索、分类、"
    "图标与点击统计；后台提供站点、分类、用户、常规设置与备份管理；"
    "支持飞牛桌面图标一键进入。默认账号 admin，默认口令 123456，首次登录需修改口令。"
)

MANIFEST_CHANGELOG = (
    "v3.0.0：新增飞牛桌面图标一键进入（安装后桌面直接点击打开门户）；"
    "新增应用中心「常规设置」，可调整站点目录、压缩包目录、登录有效期、"
    "反向代理与 HTTPS 登录凭证选项、日志级别，保存后自动重启生效；"
    "默认账号 admin、默认口令 123456，首次登录强制修改口令；"
    "上传 zip 自动建站时统一修正站点资源引用路径，避免子路径部署后样式脚本 404；"
    "站点与压缩包目录默认落在应用数据目录，可在常规设置中改到共享目录。"
)

UI_TITLE = "OneSite 导航"
UI_DESC = "建站托管 + 团队导航 + 管理后台"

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
# 共享目录由 config/resource 的 data-share 声明，框架通过 TRIM_DATA_SHARE_PATHS 下发
DATA_SHARE_PATHS="${TRIM_DATA_SHARE_PATHS:-}"
SVC_QUIET=""

# 读取「常规设置」保存项：文件不存在或无该项时返回空串（空值表示沿用应用默认值）
settings_get() {
    [ -r "${SETTINGS_FILE}" ] || return 0
    sed -n "s/^$1=//p" "${SETTINGS_FILE}" 2>/dev/null | tail -n 1
}

# 常规设置项；环境变量优先于设置文件，便于临时覆盖
ONESITE_SITES_DIR="${ONESITE_SITES_DIR:-$(settings_get ONESITE_SITES_DIR)}"
ONESITE_ZIPS_DIR="${ONESITE_ZIPS_DIR:-$(settings_get ONESITE_ZIPS_DIR)}"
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
            print_log "error: ${label}必须是绝对路径（如 /vol2/@appshare/onesite/sites），当前值: ${value}"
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
                "helpText": "保存后会自动重启 OneSite 使设置生效。目录类设置留空表示沿用当前值；填写时必须是绝对路径（如 /vol2/@appshare/onesite/sites），目录不存在会自动创建。登录有效期单位小时，默认 24。反向代理与 HTTPS 两项请按实际部署方式选择：由 nginx / 反代转发访问时开启信任代理头；通过 https 访问时开启 Cookie 仅 HTTPS 传输。",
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
    for sub in ("app", "config", "wizard", "cmd"):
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

    # 4) app/ui/config 与 3.0 描述、端口保持 8790
    ui_cfg = os.path.join(STAGE, "app", "ui", "config")
    if os.path.isfile(ui_cfg):
        with open(ui_cfg, encoding="utf-8") as fh:
            data = json.load(fh)
        app = data.get(".url", {}).get("onesite.Application", {})
        if app:
            app["port"] = "8790"
            app["desc"] = "建站托管 + 团队导航 + 管理后台（Rust 单进程）"
            with open(ui_cfg, "w", encoding="utf-8", newline="\n") as fh:
                json.dump(data, fh, ensure_ascii=False, indent=4)
                fh.write("\n")
    return STAGE


def build_app_tgz(bin_path):
    target = os.path.join(STAGE, "app.tgz")
    with tarfile.open(target, "w:gz", compresslevel=9) as tar:
        info = tarfile.TarInfo("./bin")
        info.type = tarfile.DIRTYPE
        info.mode = 0o755
        info.mtime = MTIME
        info.uid = info.gid = 0
        info.uname = info.gname = "root"
        tar.addfile(info)
        info = tarfile.TarInfo("./bin/onesite-server")
        info.size = os.path.getsize(bin_path)
        info.mode = 0o755
        info.mtime = MTIME
        info.uid = info.gid = 0
        info.uname = info.gname = "root"
        with open(bin_path, "rb") as fh:
            tar.addfile(info, fh)
    return target


def md5_of(path):
    h = hashlib.md5()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 256), b""):
            h.update(chunk)
    return h.hexdigest()


def update_manifest(version, checksum):
    path = os.path.join(STAGE, "manifest")
    lines = []
    with open(path, encoding="utf-8") as fh:
        for line in fh:
            if line.startswith("version="):
                line = 'version="%s"\n' % version
            elif line.startswith("checksum="):
                line = 'checksum="%s"\n' % checksum
            lines.append(line)
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.writelines(lines)


def _normalize_member(info):
    """Windows 上 os.chmod 不产生 Unix 权限位，打包时按角色显式归一化，
    否则解压到 fnOS 后 cmd/ 下的生命周期脚本会丢掉可执行位。"""
    if info.isdir():
        info.mode = 0o755
    elif info.name.split("/")[0] == "cmd" and "/" in info.name:
        info.mode = 0o755
    else:
        info.mode = 0o644
    info.uid = info.gid = 0
    info.uname = info.gname = "root"
    return info


def build_fpk(version):
    os.makedirs(DIST, exist_ok=True)
    fpk = os.path.join(DIST, "onesite-%s.fpk" % version)
    with tarfile.open(fpk, "w:gz", compresslevel=9) as tar:
        for name in sorted(os.listdir(STAGE)):
            tar.add(
                os.path.join(STAGE, name),
                arcname=name,
                filter=_normalize_member,
            )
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

    fpk = build_fpk(args.version)
    size = os.path.getsize(fpk)
    log("fpk: %s (%.2f MB)" % (fpk, size / 1048576.0))
    if size > MAX_FPK_BYTES:
        raise SystemExit("fpk 体积超出 8MB 上限: %d bytes" % size)
    log("done")
    return 0


if __name__ == "__main__":
    sys.exit(main())
