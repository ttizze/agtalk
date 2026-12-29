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
            sha=651f7f1da7a9256d26da9d7e2b8ed6f0f1b99ccde7d8eabfd8841cd3c1ad6120
            ;;
        Linux-x86_64|Linux-amd64)
            asset=agtalk-linux-x64
            sha=10bdbddc00289dc6e12b52ab32603d637c9d79582e6e0d7f69333c9e83e35197
            ;;
        Linux-aarch64|Linux-arm64)
            asset=agtalk-linux-arm64
            sha=6b0b634cafa17882d88464d245df506ffc1b16e7ebbf85f2fcaa08c4f050ab62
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
    url=https://github.com/ttizze/agtalk/releases/download/v0.1.3/$asset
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
