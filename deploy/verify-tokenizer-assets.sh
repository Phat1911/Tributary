#!/bin/sh
set -eu

registry=$1
script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
if [ -x "$script_dir/../target/debug/tributary-gateway" ]; then
    exec "$script_dir/../target/debug/tributary-gateway" verify-tokenizers "$registry"
fi
exec tributary verify-tokenizers "$registry"
