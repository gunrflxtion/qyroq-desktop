#!/usr/bin/env python3
import pathlib
import shutil
import subprocess

root = pathlib.Path(__file__).resolve().parents[1]
cache = root / ".cache/ubuntu-runtime-debs"
repository = root / ".cache/deb-test-repository"
repository.mkdir(exist_ok=True)
packages = {}
for path in cache.glob("*.deb"):
    fields = dict(line.split(": ", 1) for line in subprocess.check_output(
        ["dpkg-deb", "--field", str(path), "Package", "Version", "Architecture"], text=True).splitlines())
    key = (fields["Package"], fields["Architecture"])
    old = packages.get(key)
    if old is None or subprocess.run(["dpkg", "--compare-versions", fields["Version"], "gt", old[0]], check=False).returncode == 0:
        packages[key] = (fields["Version"], path)
for (name, architecture), (_, path) in packages.items():
    destination = repository / f"{name}_{architecture}.deb"
    shutil.copyfile(path, destination)
    destination.chmod(0o644)
with (repository / "Packages").open("w") as output:
    subprocess.run(["dpkg-scanpackages", ".", "/dev/null"], cwd=repository, stdout=output,
                   stderr=subprocess.DEVNULL, check=True)
print(f"PASS: offline apt repository ({len(packages)} packages)")
