#!/bin/sh
# Install the release matching this script. No root privileges needed.
(
    set -eu
    if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ] || [ "$(uname -r | cut -d. -f1)" -lt 23 ]; then
        echo 'agtalk requires Apple Silicon and macOS 14 or newer.' >&2
        exit 1
    fi
    umask 077
    dir=$(mktemp -d /tmp/agtalk.XXXXXXXX)
    trap 'rm -f "$dir/agtalk"; rmdir "$dir"' EXIT
    cd "$dir"
    url=https://github.com/ttizze/agtalk/releases/download/v0.1.0/agtalk-macos-arm64
    curl -qfsSL --proto '=https' --retry 2 "$url" -o agtalk
    echo 'ff5a3137011eb31f5f21f3ca6821288e83ac52bc498519c96c965666f664ec8b  agtalk' | shasum -a 256 -c -
    chmod 700 agtalk
    ./agtalk install
    "$HOME/.local/bin/agtalk" status
)
