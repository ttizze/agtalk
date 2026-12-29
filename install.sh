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
            sha=7af5c71aeab7f03fd41d0e5f73ecfde992a761ac1a6440b24106b7af27cf1b99
            ;;
        Linux-x86_64|Linux-amd64)
            asset=agtalk-linux-x64
            sha=bf1262b120afd24e3a385f81472c727ff8f75c7613a6e2bed60dee01f6f035ed
            ;;
        Linux-aarch64|Linux-arm64)
            asset=agtalk-linux-arm64
            sha=81539dca0cc6bc261ed68b7d09645758af3a28dbab3445b29d9dda100009fb3b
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
    url=https://github.com/ttizze/agtalk/releases/download/v0.1.1/$asset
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
