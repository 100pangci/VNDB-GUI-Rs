#!/usr/bin/env bash
# Offline regression tests: tiny upstream archives, real git apply, fake network and cargo.
set -euo pipefail
SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/update_cpui.sh"
W="$(mktemp -d)"
trap 'rm -rf "$W"' EXIT
export FIXTURES="$W/archives"
mkdir -p "$FIXTURES" "$W/bin"
export PATH="$W/bin:$PATH"
export CARGO_FAIL=false MOCK_VERSION=1.1.0
cat > "$W/bin/curl" <<'MOCK'
#!/usr/bin/env bash
set -eu
url= out=
while (( $# )); do
    case "$1" in
        https://*) url="$1" ;;
        -o) out="$2"; shift ;;
    esac
    shift
done
if [[ "$url" == */api/v1/crates/cpui ]]; then
    printf '{"crate":{"max_stable_version":"%s"}}\n' "$MOCK_VERSION"
else
    cp "$FIXTURES/${url##*/}" "$out"
fi
MOCK
cat > "$W/bin/cargo" <<'MOCK'
#!/usr/bin/env bash
set -eu
if [[ "$1" == check ]]; then echo 'updated lock' > Cargo.lock; fi
if [[ "$1" == test && "$CARGO_FAIL" == true ]]; then exit 42; fi
MOCK
chmod +x "$W/bin/"*

OLD="$W/cpui-1.0.0"
NEW="$W/cpui-1.1.0"
mkdir "$OLD" "$NEW"
printf '[package]\nversion = "1.0.0"\n' > "$OLD/Cargo.toml"
printf '[package]\nversion = "1.1.0"\n' > "$NEW/Cargo.toml"
printf '%s\n' before1 before2 before3 old-value after1 after2 after3 unrelated > "$OLD/api.txt"
mkdir "$W/generator"
cp "$OLD/api.txt" "$W/generator/api.txt"
git -C "$W/generator" init -q
git -C "$W/generator" add api.txt
sed -i 's/old-value/local-value/' "$W/generator/api.txt"
git -C "$W/generator" diff --full-index > "$W/local.patch"
# The previous updater applied this patch on an earlier release but never refreshed blob IDs.
sed -i 's/^unrelated$/old-upstream-context/' "$OLD/api.txt"
tar -czf "$FIXTURES/cpui-1.0.0.crate" -C "$W" cpui-1.0.0

prepare() {
    REPO="$W/$1"
    mkdir -p "$REPO/scripts" "$REPO/app/vendor/patches"
    cp "$SCRIPT" "$REPO/scripts/"
    cp -a "$OLD" "$REPO/app/vendor/cpui"
    cp "$W/local.patch" "$REPO/app/vendor/patches/"
    git -C "$REPO/app/vendor/cpui" apply "$W/local.patch"
    echo 'original lock' > "$REPO/app/Cargo.lock"
    cp -a "$REPO/app" "$REPO/before"
}
candidate() {
    sed "$1" "$OLD/api.txt" > "$NEW/api.txt"
    tar -czf "$FIXTURES/cpui-1.1.0.crate" -C "$W" cpui-1.1.0
}
expect_status() {
    local expected="$1" code=0
    shift
    bash "$REPO/scripts/update_cpui.sh" "$@" > "$REPO/log" 2>&1 || code=$?
    if [[ "$code" != "$expected" ]]; then cat "$REPO/log" >&2; echo "expected $expected, got $code" >&2; exit 1; fi
}
verify_replay() {
    local replay="$REPO/replay"
    cp -a "$NEW" "$replay"
    git -C "$replay" apply "$REPO/app/vendor/patches/local.patch"
    diff -ru "$replay" "$REPO/app/vendor/cpui"
    grep -qx 'updated lock' "$REPO/app/Cargo.lock"
}

prepare direct
candidate 's/old-upstream-context/upstream-change/'
expect_status 10 --check
diff -ru "$REPO/before" "$REPO/app"
MOCK_VERSION=bad expect_status 1 --check
diff -ru "$REPO/before" "$REPO/app"
expect_status 0
verify_replay
expect_status 0 --check

prepare context-drift
candidate 's/after3/upstream-context/'
expect_status 0
grep -q '三方重放' "$REPO/log"
verify_replay
grep -qx 'upstream-context' "$REPO/app/vendor/cpui/api.txt"
grep -qx 'local-value' "$REPO/app/vendor/cpui/api.txt"

prepare conflict
candidate 's/old-value/upstream-value/'
expect_status 1
grep -q '实际冲突' "$REPO/log"
diff -ru "$REPO/before" "$REPO/app"

prepare cargo-failure
candidate 's/old-upstream-context/upstream-change/'
CARGO_FAIL=true expect_status 42
diff -ru "$REPO/before" "$REPO/app"

echo 'CPUI updater: version check, direct replay, three-way context drift, conflict and rollback passed.'
