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
            sha=813048b83cfba27189cf0c888a89cb1108c86361c30d9b025907b9cc1e9cafa6
            ;;
        Linux-x86_64|Linux-amd64)
            asset=agtalk-linux-x64
            sha=7de7faf44afcac307f0733f5b3a1fe3a7bb5eb9607103fc5e7dd37a48b728bf3
            ;;
        Linux-aarch64|Linux-arm64)
            asset=agtalk-linux-arm64
            sha=52ebbeb875250d8fa970b6d3e85a128f29b9ba3b7386326fe9cf004ca2edd97d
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
    ./agtalk install "$@"
    "$HOME/.local/bin/agtalk" status
)
