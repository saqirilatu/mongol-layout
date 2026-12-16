#!/usr/bin/env bash
# 打包 Linux / macOS C ABI 发布包：libmongol_layout.so|dylib + 头文件 + zip
#
#   ./tools/package-kernel.sh 0.1.0
#
set -euo pipefail

VERSION="${1:?用法: ./tools/package-kernel.sh <version>}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

case "$(uname -s)" in
  Linux)  OS=linux  ; LIB=libmongol_layout.so    ; EXT=so  ;;
  Darwin) OS=macos  ; LIB=libmongol_layout.dylib ; EXT=dylib ;;
  *) echo "不支持的平台: $(uname -s)"; exit 1 ;;
esac

case "$(uname -m)" in
  x86_64|amd64) ARCH=x86_64 ;;
  arm64|aarch64) ARCH=aarch64 ;;
  *) echo "不支持的架构: $(uname -m)"; exit 1 ;;
esac

OUT="$ROOT/tools/out/mongol-layout-c-${OS}-${ARCH}"
ZIP="$ROOT/tools/out/mongol-layout-c-${OS}-${ARCH}.zip"

echo "==> mongol-layout $VERSION（ABI 2，${OS}-${ARCH}）"
cargo build --release

rm -rf "$OUT" "$ZIP"
mkdir -p "$OUT/docs"
cp "target/release/$LIB" "$OUT/"
cp include/mongol_layout.h "$OUT/"
for f in README.md README.zh-CN.md USAGE.md LICENSE NOTICE CHANGELOG.md; do
  [ -f "$f" ] && cp "$f" "$OUT/"
done
cp docs/*.md "$OUT/docs/"

cat > "$OUT/VERSION.txt" <<EOF
mongol_layout $VERSION (${OS}-${ARCH})
ABI: 2 (mongol_version())
built: $(date -u '+%Y-%m-%d %H:%M:%S UTC')
host: $(uname -sm)
EOF

# zip 里不要多一层目录
(cd "$OUT" && zip -qr "$ZIP" .)

echo "  产物: $ZIP"
echo "  SHA256: $(shasum -a 256 "$ZIP" | awk '{print $1}' 2>/dev/null || sha256sum "$ZIP" | awk '{print $1}')"
echo "导出符号检查:"
nm -D --defined-only "target/release/$LIB" 2>/dev/null | grep -c ' T mongol_' || \
  nm -gU "target/release/$LIB" | grep -c ' _mongol_' || true
