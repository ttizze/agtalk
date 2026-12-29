#!/bin/sh
# Install the release matching this script. No root privileges needed.
(
    set -eu
    os=$(uname -s)
    arch=$(uname -m)
    case "$os-$arch" in
        Darwin-arm64)
            if [ "$(uname -r | cut -d. -f1)" -lt 23 ]; then
                echo 'agtalk requires macOS 14 or newer.' >&2
                exit 1
            fi
            asset=agtalk-macos-arm64
            sha=ff5a3137011eb31f5f21f3ca6821288e83ac52bc498519c96c965666f664ec8b
            ;;
        Linux-x86_64|Linux-amd64)
            asset=agtalk-linux-x64
            sha=d442c93ce12d98fd21a2d7a4a2bfd3e26c69d06c5c001ab5568096a0bba8a50d
            ;;
        Linux-aarch64|Linux-arm64)
            asset=agtalk-linux-arm64
            sha=8a3b1a900a443cbc14c63a993724d55fe7575870178ac52bf50d6129dc2a706a
            ;;
        *)
            echo "Unsupported system: $os $arch" >&2
            exit 1
            ;;
    esac
    if [ "$os" = Linux ] && ! systemctl --user show-environment >/dev/null 2>&1; then
        echo 'agtalk requires a running systemd user session. Run as your login user without sudo.' >&2
        exit 1
    fi
    umask 077
    dir=$(mktemp -d "$HOME/.agtalk-install.XXXXXXXX")
    trap 'rm -f "$dir/agtalk"; rmdir "$dir"' EXIT
    cd "$dir"
    url=https://github.com/ttizze/agtalk/releases/download/v0.1.0/$asset
    curl -qfsSL --proto '=https' --retry 2 "$url" -o agtalk
    if [ "$os" = Linux ]; then
        echo "$sha  agtalk" | sha256sum -c -
    else
        echo "$sha  agtalk" | shasum -a 256 -c -
    fi
    chmod 700 agtalk
    ./agtalk install
    "$HOME/.local/bin/agtalk" status
)
