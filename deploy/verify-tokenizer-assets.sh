#!/bin/sh
set -eu

registry=$1
root=$(dirname "$registry")
entries=$(awk '
    /^[[:space:]]*asset_path[[:space:]]*=/ {
        line = $0
        sub(/^[^=]*=[[:space:]]*"/, "", line)
        sub(/"[[:space:]]*$/, "", line)
        asset = line
    }
    /^[[:space:]]*asset_sha256[[:space:]]*=/ {
        line = $0
        sub(/^[^=]*=[[:space:]]*"/, "", line)
        sub(/"[[:space:]]*$/, "", line)
        if (asset == "") exit 1
        print asset " " line
        asset = ""
    }
    END { if (asset != "") exit 1 }
' "$registry")

[ -n "$entries" ]
while IFS=' ' read -r asset expected; do
    path=$root/$asset
    actual=$(sha256sum "$path")
    actual=${actual%% *}
    if [ "$actual" != "$expected" ]; then
        echo "tokenizer asset sha256 mismatch: $path" >&2
        exit 1
    fi
done <<EOF
$entries
EOF
