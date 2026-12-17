#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
exe=${1:?Windows EXE required}
out=$(realpath -m "${2:?output ZIP required}")
[[ $out == *.zip && ! -e $out ]]
file -b "$exe" | grep -q 'PE32+.*GUI.*x86-64'
temp=$(mktemp -d)
trap 'rm -r -- "$temp"' EXIT
mkdir "$temp/browser-extension"
cp browser-extension/{manifest.json,worker.js} "$temp/browser-extension/"
cp LICENSE packaging/alacritty-terminal.LICENSE packaging/native-windows/{README.md,Register-Tab.ps1} "$temp/"
cp "$exe" "$temp/qyroq.exe"
(cd "$temp" && sha256sum qyroq.exe Register-Tab.ps1 browser-extension/* >SHA256SUMS && zip -qr "$out" .)
unzip -tq "$out"
