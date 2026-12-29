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
            sha=c0b6354ca570421f31b0651e204ffb7cf6f1cbd1cd5a956609bf7a429f5b617f
            ;;
        Linux-x86_64|Linux-amd64)
            asset=agtalk-linux-x64
            sha=60d2b8e696063f5d371c92c67437b6b35b4aeaa1dbc6e580497aaded8cdd248b
            ;;
        Linux-aarch64|Linux-arm64)
            asset=agtalk-linux-arm64
            sha=2929af81deb571635d056334a0946cd6e8d3838ccce70ff4ed61c0b98409b75f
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
    url=https://github.com/ttizze/agtalk/releases/download/v0.1.2/$asset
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
