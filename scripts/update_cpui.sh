#!/usr/bin/env bash
# 检查 crates.io 上 CPUI 的最新稳定版，若比内置副本新就下载、替换并重放补丁。
#
# 用法：
#   scripts/update_cpui.sh              # 检查并在需要时更新（可被 CI 调用）
#   scripts/update_cpui.sh --check      # 只检查：有更新时退出码 10，无更新 0
#
# 更新成功后会在仓库根目录留下改动（vendor/cpui 与 Cargo.lock），由调用方提交/开 PR。
# 补丁冲突时脚本失败（退出码 1），不会留下半成品：vendor/cpui 会被恢复原状。

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VENDOR="$ROOT/app/vendor/cpui"
PATCHES="$ROOT/app/vendor/patches"
CRATE=cpui
CHECK_ONLY=false
if [[ "${1:-}" == "--check" ]]; then
    CHECK_ONLY=true
fi

current_version() {
    # 从内置副本的 Cargo.toml 读取版本（cargo 规范化后的 [package] 一节）。
    sed -n 's/^version = "\(.*\)"$/\1/p' "$VENDOR/Cargo.toml" | head -n1
}

latest_version() {
    # 不用 jq / python（Windows Git Bash 里的 python3 可能是商店别名）：JSON 里取字段即可。
    curl --proto '=https' --tlsv1.2 -sSf "https://crates.io/api/v1/crates/$CRATE" \
        -H 'User-Agent: vndb-gui-cpui-updater' \
        | sed -n 's/.*"max_stable_version":"\([^"]*\)".*/\1/p' | head -n1
}

# 版本比较：a 比 b 新时返回 0。用 sort -V，任何 GNU coreutils 环境都有。
is_newer() {
    [[ "$1" != "$2" ]] && [[ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -n1)" == "$1" ]]
}

OLD="$(current_version)"
NEW="$(latest_version)"
echo "内置 CPUI: $OLD，crates.io 最新稳定版: $NEW"

if ! is_newer "$NEW" "$OLD"; then
    echo "已是最新，无需更新。"
    exit 0
fi
if $CHECK_ONLY; then
    echo "发现新版本 $NEW。"
    exit 10
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "下载 $CRATE-$NEW…"
curl --proto '=https' --tlsv1.2 -sSfL "https://static.crates.io/crates/$CRATE/$CRATE-$NEW.crate" \
    -o "$WORK/$CRATE-$NEW.crate"
tar -xzf "$WORK/$CRATE-$NEW.crate" -C "$WORK"

# 替换前备份，补丁失败时恢复，避免留下无法编译的半成品。
BACKUP="$WORK/cpui-$OLD"
cp -a "$VENDOR" "$BACKUP"
rm -rf "$VENDOR"
mkdir -p "$VENDOR"
cp -a "$WORK/$CRATE-$NEW/." "$VENDOR/"

shopt -s nullglob
PATCH_FILES=("$PATCHES"/*.patch)
shopt -u nullglob
if (( ${#PATCH_FILES[@]} == 0 )); then
    echo "错误：$PATCHES 下没有补丁文件。" >&2
    rm -rf "$VENDOR" && cp -a "$BACKUP" "$VENDOR"
    exit 1
fi

for patch in "${PATCH_FILES[@]}"; do
    echo "应用补丁 $(basename "$patch")…"
    if ! git -C "$VENDOR" apply --check -p1 "$patch"; then
        echo "" >&2
        echo "错误：补丁 $(basename "$patch") 无法应用到 CPUI $NEW。" >&2
        echo "上游代码可能改了补丁触及的部分，需要人工更新 $PATCHES 后重试。" >&2
        rm -rf "$VENDOR" && cp -a "$BACKUP" "$VENDOR"
        exit 1
    fi
    git -C "$VENDOR" apply -p1 "$patch"
done

# 补丁基于 0.1.3 的 crate 目录结构；带上 README/LICENSE/NOTICE 一起随副本分发。
for file in LICENSE NOTICE README.md; do
    [[ -e "$VENDOR/$file" ]] || { echo "警告：新版本缺少 $file" >&2; }
done

echo "刷新 Cargo.lock（不带 --locked）…"
(cd "$ROOT/app" && cargo check --quiet)
(cd "$ROOT/app" && cargo test --quiet --lib)

echo "CPUI 已从 $OLD 更新到 $NEW，补丁已重放，Cargo.lock 已刷新。"
