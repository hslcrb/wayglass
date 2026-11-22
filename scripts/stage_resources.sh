#!/bin/sh
# Copies a Heritrix home and a Java runtime into resources/ so a locally built
# desktop app can find them at run time.
#
# usage: scripts/stage_resources.sh <heritrix home> <java home> [--clean]
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
HERITRIX=${1:?path to a heritrix-3.19.0 home}
JAVA=${2:?path to a JRE 21 home}
MODE=${3:-}

rm -rf "$ROOT/resources/heritrix" "$ROOT/resources/jre"
mkdir -p "$ROOT/resources"

if [ "$MODE" = "--clean" ]; then
    exit 0
fi

cp -R "$HERITRIX" "$ROOT/resources/heritrix"
cp -R "$JAVA" "$ROOT/resources/jre"
echo "staged $HERITRIX and $JAVA into $ROOT/resources"
