#!/usr/bin/env bash
# Download the small GGUF model the server integration tests use
# (SmolLM2-135M-Instruct, Q4_0, about 92 MB) and check its sha256.
#
# Usage: scripts/fetch-test-model.sh [DIR]
# DIR defaults to ./test-models. Prints the model path on success, so:
#   export MULLAMA_TEST_MODEL="$(scripts/fetch-test-model.sh)"
set -euo pipefail

DIR="${1:-test-models}"
FILE="SmolLM2-135M-Instruct-Q4_0.gguf"
# Pinned to a commit of bartowski/SmolLM2-135M-Instruct-GGUF.
REV="09816acd5d99df7be770d85ea30822623dab342c"
URL="https://huggingface.co/bartowski/SmolLM2-135M-Instruct-GGUF/resolve/${REV}/${FILE}"
SHA256="bcc3af2849ad6095af57e9b5cd43775256efdc66e306acb529172f92d0c04b03"

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

mkdir -p "$DIR"
TARGET="$DIR/$FILE"

if [ -f "$TARGET" ] && [ "$(sha256_of "$TARGET")" = "$SHA256" ]; then
    echo "$TARGET"
    exit 0
fi

curl -fsSL --retry 3 -o "$TARGET.part" "$URL"
ACTUAL="$(sha256_of "$TARGET.part")"
if [ "$ACTUAL" != "$SHA256" ]; then
    rm -f "$TARGET.part"
    echo "sha256 mismatch for $FILE: expected $SHA256, got $ACTUAL" >&2
    exit 1
fi
mv "$TARGET.part" "$TARGET"
echo "$TARGET"
