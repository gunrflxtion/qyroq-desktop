#!/usr/bin/env bash
QYROQ_ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
QYROQ_SDK_SOURCE="$QYROQ_ROOT/.cache/sdk"
if [[ -d "$QYROQ_SDK_SOURCE/usr/lib/x86_64-linux-gnu/pkgconfig" ]]; then
    QYROQ_SDK="${XDG_CACHE_HOME:-$HOME/.cache}/qyroq-sdk/$(printf '%s' "$QYROQ_ROOT" | cksum | cut -d' ' -f1)"
    mkdir -p "$(dirname -- "$QYROQ_SDK")"
    ln -sfn -- "$QYROQ_SDK_SOURCE" "$QYROQ_SDK"
    qyroq_prepend_path() {
        local name="$1" value="$2" current="${!1-}"
        case ":$current:" in
            *":$value:"*) ;;
            *) printf -v "$name" '%s' "$value${current:+:$current}"; export "$name" ;;
        esac
    }
    qyroq_prepend_path PKG_CONFIG_PATH "$QYROQ_SDK/usr/share/pkgconfig"
    qyroq_prepend_path PKG_CONFIG_PATH "$QYROQ_SDK/usr/lib/x86_64-linux-gnu/pkgconfig"
    export PKG_CONFIG_SYSROOT_DIR="$QYROQ_SDK"
    qyroq_prepend_path LIBRARY_PATH "$QYROQ_SDK/usr/lib/x86_64-linux-gnu"
    unset -f qyroq_prepend_path
fi
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

