#!/bin/sh
# Builds the release artifacts for Linux and Windows.
#
#   scripts/package_release.sh <heritrix home> <linux jre home> <windows jre home> [version]
#
# Each platform gets two archives so no single download is large:
#   wayglass-<platform>.tar.gz|zip        binary, Heritrix, docs, install.sh
#   wayglass-jre21-<platform>.tar.gz|zip  the trimmed Java 21 runtime (resources/jre)
# Extracting both into the same folder gives the complete package.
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
mkdir -p "$DIST"

stage_heritrix() {
    target=$1
    mkdir -p "$target/resources"
    cp -R "$HERITRIX" "$target/resources/heritrix"
    find "$target/resources/heritrix" -name "*.log" -maxdepth 2 -delete 2>/dev/null || true
    rm -rf "$target/resources/heritrix/jobs" "$target/resources/heritrix/scratch"
    cp "$ROOT/README.md" "$ROOT/README_ko.md" "$ROOT/LICENSE" "$ROOT/NOTICE" "$target/"
}

stage_jre() {
    target=$1
    jre=$2
    mkdir -p "$target/resources"
    cp -R "$jre" "$target/resources/jre"
}

# linux
stage_heritrix "$DIST/build-linux-cli"
cp "$BIN_LINUX" "$DIST/build-linux-cli/wayglass"
cat > "$DIST/build-linux-cli/install.sh" <<'EOF'
#!/bin/sh
# Links wayglass into your PATH. Replaying an archive needs nothing else;
# archiving uses the bundled Heritrix and the Java runtime from the jre package.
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
chmod +x "$DIST/build-linux-cli/install.sh"
tar -C "$DIST/build-linux-cli" -czf "$DIST/wayglass-linux-x64.tar.gz" .

stage_jre "$DIST/build-linux-jre" "$JRE_LINUX"
tar -C "$DIST/build-linux-jre" -czf "$DIST/wayglass-jre21-linux-x64.tar.gz" .

# windows
stage_heritrix "$DIST/build-windows-cli"
cp "$BIN_WINDOWS" "$DIST/build-windows-cli/wayglass.exe"
stage_jre "$DIST/build-windows-jre" "$JRE_WINDOWS"

python3 - "$DIST" <<'PY'
import os, sys, zipfile
dist = sys.argv[1]
def pack(src, out):
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for root, dirs, files in os.walk(src):
            dirs.sort()
            for name in sorted(files):
                full = os.path.join(root, name)
                zf.write(full, os.path.relpath(full, src))
pack(os.path.join(dist, "build-windows-cli"), os.path.join(dist, "wayglass-windows-x64.zip"))
pack(os.path.join(dist, "build-windows-jre"), os.path.join(dist, "wayglass-jre21-windows-x64.zip"))
PY

rm -rf "$DIST"/build-*
(cd "$ROOT" && git archive --format=tar.gz --prefix="wayglass-$VERSION/" -o "$DIST/wayglass-$VERSION-source.tar.gz" HEAD 2>/dev/null || true)

: > "$DIST/SHA256SUMS"
for file in "$DIST"/*.tar.gz "$DIST"/*.zip; do
    (cd "$DIST" && sha256sum "$(basename "$file")" >> SHA256SUMS)
done
cat "$DIST/SHA256SUMS"
ls -l "$DIST"
