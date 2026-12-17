#!/usr/bin/env bash
set -euo pipefail
QYROQ_ROOT="$(cd -- "$(dirname -- "$0")/.." && pwd)"
cd "$QYROQ_ROOT"
mkdir -p output
QYROQ_VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)-10"
QYROQ_DOCKER_ARGS=(--rm --security-opt no-new-privileges -e "QYROQ_PACKAGE=/packages/qyroq_${QYROQ_VERSION}_amd64.deb" -v "$QYROQ_ROOT/dist:/packages:ro")
if [[ -d .cache/ubuntu-runtime-debs ]]; then
    python3 scripts/deb-test-repository.py
    QYROQ_DOCKER_ARGS+=(--network none -v "$QYROQ_ROOT/.cache/deb-test-repository:/runtime:ro")
fi
docker run "${QYROQ_DOCKER_ARGS[@]}" ubuntu:24.04 bash -c '
    set -euo pipefail
    echo "path-include=/usr/share/doc/qyroq/*" > /etc/dpkg/dpkg.cfg.d/zz-qyroq-docs
    if [[ -d /runtime ]]; then
        echo "deb [trusted=yes] file:/runtime ./" > /tmp/qyroq-local.list
        apt-get -o Dir::Etc::sourcelist=/tmp/qyroq-local.list -o Dir::Etc::sourceparts=- update
        DEBIAN_FRONTEND=noninteractive apt-get -o Dir::Etc::sourcelist=/tmp/qyroq-local.list -o Dir::Etc::sourceparts=- install -y --no-install-recommends "$QYROQ_PACKAGE"
    else
        apt-get -o Acquire::Retries=1 -o Acquire::http::Timeout=20 -o Acquire::https::Timeout=20 update
        DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=1 -o Acquire::http::Timeout=20 -o Acquire::https::Timeout=20 install -y --no-install-recommends "$QYROQ_PACKAGE"
    fi
    sha256sum /usr/bin/qyroq
    dpkg-query -W qyroq
    ldd /usr/bin/qyroq | tee /tmp/qyroq-ldd
    if grep -q "not found" /tmp/qyroq-ldd; then
        cat /tmp/qyroq-ldd
        exit 1
    fi
    ls -l /usr/share/applications/io.qyroq.Desktop.desktop /usr/share/doc/qyroq/docs/ROADMAP.md
    dpkg --remove qyroq
    test ! -e /usr/bin/qyroq
    echo "PASS: clean install, runtime links, launcher, docs, removal Ubuntu 24.04"
' > output/deb-install-test.log 2>&1
tail -1 output/deb-install-test.log
