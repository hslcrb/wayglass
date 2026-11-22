#!/bin/sh
# Builds the release artifacts for Linux and Windows.
#
# usage: scripts/package_release.sh <heritrix home> <linux jre home> <windows jre home> [version]
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
HERITRIX=${1:?path to a heritrix-3.19.0 home}
JRE_LINUX=${2:?path to a linux JRE 21 home}
JRE_WINDOWS=${3:?path to a windows JRE 21 home}
VERSION=${4:-0.1.0}

DIST="$ROOT/dist"
BIN_LINUX="$ROOT/target/release/wayglass"
BIN_WINDOWS="$ROOT/target/x86_64-pc-windows-gnu/release/wayglass.exe"

for file in "$BIN_LINUX" "$BIN_WINDOWS"; do
    if [ ! -f "$file" ]; then
        echo "missing build: $file" >&2
        exit 1
    fi
done

rm -rf "$DIST"
mkdir -p "$DIST/linux" "$DIST/windows"

stage() {
    target=$1
    jre=$2
    mkdir -p "$target/resources"
    cp -R "$HERITRIX" "$target/resources/heritrix"
    cp -R "$jre" "$target/resources/jre"
    cp "$ROOT/README.md" "$ROOT/README_ko.md" "$ROOT/LICENSE" "$ROOT/NOTICE" "$target/"
    find "$target/resources/heritrix" -name "*.log" -maxdepth 2 -delete 2>/dev/null || true
    rm -rf "$target/resources/heritrix/jobs" "$target/resources/heritrix/scratch"
}

stage "$DIST/linux" "$JRE_LINUX"
cp "$BIN_LINUX" "$DIST/linux/wayglass"
cat > "$DIST/linux/install.sh" <<'EOF'
#!/bin/sh
# Links wayglass into your PATH. Replay needs nothing else; archiving uses the
# bundled Heritrix and Java runtime in ./resources.
set -eu
HERE=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
TARGET="${1:-/usr/local/bin}"
if [ -w "$TARGET" ]; then
    ln -sf "$HERE/wayglass" "$TARGET/wayglass"
else
    echo "run: sudo ln -sf $HERE/wayglass $TARGET/wayglass"
fi
echo "try: $HERE/wayglass doctor"
EOF
chmod +x "$DIST/linux/install.sh"

stage "$DIST/windows" "$JRE_WINDOWS"
cp "$BIN_WINDOWS" "$DIST/windows/wayglass.exe"

tar -C "$DIST/linux" -czf "$DIST/wayglass-linux-x64.tar.gz" .
python3 - "$DIST/windows" "$DIST/wayglass-windows-x64.zip" <<'PY'
import os, sys, zipfile
src, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
    for root, dirs, files in os.walk(src):
        dirs.sort()
        for name in sorted(files):
            full = os.path.join(root, name)
            zf.write(full, os.path.relpath(full, src))
PY
(cd "$ROOT" && git archive --format=tar.gz --prefix="wayglass-$VERSION/" -o "$DIST/wayglass-$VERSION-source.tar.gz" HEAD 2>/dev/null || true)

: > "$DIST/SHA256SUMS"
for file in "$DIST/wayglass-linux-x64.tar.gz" "$DIST/wayglass-windows-x64.zip"; do
    (cd "$DIST" && sha256sum "$(basename "$file")" >> SHA256SUMS)
done
cat "$DIST/SHA256SUMS"
ls -lh "$DIST"/*.tar.gz "$DIST"/*.zip
