#!/usr/bin/env bash
# Script is runnable from the repo or Git Bash. --check returns 10 for a newer stable version.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VENDOR="$ROOT/app/vendor/cpui"
PATCHES="$ROOT/app/vendor/patches"
LOCK="$ROOT/app/Cargo.lock"

case "${1:-}" in
    ""|--check) ;;
    *) echo "用法：$0 [--check]" >&2; exit 2 ;;
esac
if (( $# > 1 )); then echo "用法：$0 [--check]" >&2; exit 2; fi

fail() { echo "CPUI 更新失败：$*" >&2; exit 1; }
version_of() { sed -n 's/^version = "\(.*\)"$/\1/p' "$1/Cargo.toml" | head -n1; }
fetch() {
    curl --proto '=https' --tlsv1.2 --retry 3 --connect-timeout 15 --max-time 90 -sSfL \
        -H 'User-Agent: vndb-gui-cpui-updater' "$@"
}
OLD="$(version_of "$VENDOR")"
metadata="$(fetch https://crates.io/api/v1/crates/cpui)" || fail "无法读取 crates.io 版本。"
NEW="$(sed -n 's/.*"max_stable_version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' <<< "$metadata" | head -n1)"
[[ "$OLD" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$NEW" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
    fail "版本解析失败（本地：${OLD:-未知}，上游：${NEW:-未知}）。"
echo "内置 CPUI: $OLD，crates.io 最新稳定版: $NEW"
if [[ "$OLD" == "$NEW" || "$(printf '%s\n%s\n' "$OLD" "$NEW" | sort -V | tail -n1)" != "$NEW" ]]; then
    echo "无需更新。"
    exit 0
fi
if [[ "${1:-}" == --check ]]; then exit 10; fi

WORK="$(mktemp -d)"
CANDIDATE="$WORK/cpui-$NEW"
BASE="$WORK/cpui-$OLD"
restore=false
had_lock=false
cleanup() {
    if $restore; then
        echo '验证失败，恢复内置 CPUI、锁文件与原补丁。' >&2
        rm -rf "$VENDOR" "$PATCHES"
        mv "$WORK/vendor-before" "$VENDOR"
        mv "$WORK/patches-before" "$PATCHES"
        if $had_lock; then mv "$WORK/lock-before" "$LOCK"; else rm -f "$LOCK"; fi
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

download() {
    local version="$1" archive="$WORK/cpui-$1.crate"
    echo "下载 CPUI $version…"
    fetch "https://static.crates.io/crates/cpui/cpui-$version.crate" -o "$archive" ||
        fail "无法下载 CPUI $version。"
    tar -xzf "$archive" -C "$WORK"
    [[ "$(version_of "$WORK/cpui-$version")" == "$version" ]] ||
        fail "下载的 CPUI 包版本不是 $version。"
}
checkpoint() {
    local dir="$1" message="$2"
    git -C "$dir" -c user.name='CPUI Updater' -c user.email='cpui-updater@invalid' \
        -c core.hooksPath=/dev/null commit --allow-empty -qm "$message"
}

shopt -s nullglob
PATCH_FILES=("$PATCHES"/*.patch)
shopt -u nullglob
(( ${#PATCH_FILES[@]} > 0 )) || fail "app/vendor/patches 下没有补丁文件。"

download "$NEW"
git -C "$CANDIDATE" -c init.templateDir= init --quiet
git -C "$CANDIDATE" config core.autocrlf false
git -C "$CANDIDATE" add -f .
checkpoint "$CANDIDATE" "Pristine CPUI $NEW"
mkdir "$WORK/rebased"

seed_base() {
    # A patch may have applied directly to OLD without refreshing its blob IDs.
    # Recreate the series on the exact old crate, then use those real preimages.
    download "$OLD"
    git -C "$BASE" -c init.templateDir= init --quiet
    git -C "$BASE" config core.autocrlf false
    git -C "$BASE" add -f .
    checkpoint "$BASE" "Pristine CPUI $OLD"
    mkdir "$WORK/normalized"
    local patch name
    for patch in "${PATCH_FILES[@]}"; do
        name="$(basename "$patch")"
        git -C "$BASE" apply --index -p1 "$patch" ||
            fail "补丁 $name 与锁定的上游 CPUI $OLD 不一致，无法进行三方重放。"
        git -C "$BASE" diff --cached --binary --full-index --no-ext-diff HEAD > "$WORK/normalized/$name"
        checkpoint "$BASE" "Recreate $name on CPUI $OLD"
    done
    git -C "$CANDIDATE" fetch --quiet --no-tags "$BASE" HEAD
}
for patch in "${PATCH_FILES[@]}"; do
    name="$(basename "$patch")"
    echo "重放 $name…"
    if git -C "$CANDIDATE" apply --check --index -p1 "$patch"; then
        git -C "$CANDIDATE" apply --index -p1 "$patch"
    else
        echo "普通重放失败，尝试以 CPUI $OLD 为基线三方重放。"
        [[ -d "$BASE" ]] || seed_base
        git -C "$CANDIDATE" apply --3way --index -p1 "$WORK/normalized/$name" ||
            fail "$name 与 CPUI $NEW 有实际冲突；原版本未改动。"
    fi
    git -C "$CANDIDATE" diff --cached --binary --full-index --no-ext-diff HEAD > "$WORK/rebased/$name"
    [[ -s "$WORK/rebased/$name" ]] ||
        fail "$name 已被上游吸收或不再产生变化；请检查语义后调整补丁清单。"
    checkpoint "$CANDIDATE" "Replay $name on CPUI $NEW"
done
rm -rf "$CANDIDATE/.git"
for file in LICENSE NOTICE README.md; do
    [[ -e "$CANDIDATE/$file" ]] || echo "警告：新版本缺少 $file" >&2
done

cp -a "$VENDOR" "$WORK/vendor-before"
cp -a "$PATCHES" "$WORK/patches-before"
if [[ -f "$LOCK" ]]; then cp -p "$LOCK" "$WORK/lock-before"; had_lock=true; fi
restore=true
rm -rf "$VENDOR"
mv "$CANDIDATE" "$VENDOR"
for patch in "${PATCH_FILES[@]}"; do cp "$WORK/rebased/$(basename "$patch")" "$patch"; done

(
    cd "$ROOT/app"
    cargo check --quiet
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --quiet --locked
)
restore=false
echo "CPUI 已从 $OLD 更新到 $NEW，补丁基线和 Cargo.lock 已同步。"
