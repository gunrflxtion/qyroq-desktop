#!/usr/bin/env python3
"""Extract authenticated apt repository packages into a private development SDK."""
import concurrent.futures
import hashlib
import os
import pathlib
import shlex
import subprocess
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[1]
CACHE = ROOT / ".cache"
SDK = CACHE / "sdk"
DEBS = CACHE / "debs"
DEBS.mkdir(parents=True, exist_ok=True)
SDK.mkdir(parents=True, exist_ok=True)
plan = subprocess.check_output([
    "apt-get", "--print-uris", "--yes", "--download-only", "--no-install-recommends",
    "-o", "Debug::NoLocking=true", "install", "libgtk-4-dev", "libadwaita-1-dev",
    "libsqlite3-dev", "xdotool", "xvfb",
], text=True)
packages = [shlex.split(line) for line in plan.splitlines() if line.startswith("'")]


def download(package):
    url, name, size, checksum = package
    destination = DEBS / name
    if not destination.exists():
        with urllib.request.urlopen(url, timeout=60) as source:
            destination.write_bytes(source.read())
    data = destination.read_bytes()
    algorithm, expected = checksum.split(":", 1)
    algorithm = {"MD5Sum": "md5", "SHA256": "sha256"}[algorithm]
    if len(data) != int(size) or hashlib.new(algorithm, data).hexdigest() != expected:
        destination.unlink()
        raise RuntimeError(f"Checksum mismatch: {name}")
    return destination


with concurrent.futures.ThreadPoolExecutor(max_workers=6) as executor:
    for package in executor.map(download, packages):
        subprocess.run(["dpkg-deb", "-x", str(package), str(SDK)], check=True)
for link in (SDK / "usr/lib/x86_64-linux-gnu").glob("*.so*"):
    if link.is_symlink() and not link.exists():
        runtime = pathlib.Path("/usr/lib/x86_64-linux-gnu") / os.readlink(link)
        if runtime.exists():
            link.unlink()
            link.symlink_to(runtime)
print(f"SDK siap: {SDK} ({len(packages)} paket; tanpa instalasi sistem)")

