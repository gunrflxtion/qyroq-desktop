#!/usr/bin/env python3
"""Register the local Qyroq binary for the chosen browser only."""
import argparse, json, os, pathlib, tempfile
parser = argparse.ArgumentParser()
parser.add_argument("browser", choices=["chromium","google-chrome","microsoft-edge"])
parser.add_argument("binary", type=pathlib.Path)
options = parser.parse_args()
binary = options.binary.resolve(strict=True)
if not binary.is_file() or not os.access(binary, os.X_OK):
    parser.error("Choose the executable qyroq file")
root = pathlib.Path(os.environ.get("XDG_CONFIG_HOME") or pathlib.Path.home()/".config")
folder = root/options.browser/"NativeMessagingHosts"
folder.mkdir(parents=True, exist_ok=True, mode=0o700)
dest = folder/"io.qyroq.tab.json"
manifest = dict(name="io.qyroq.tab",description="Qyroq shared tab",path=str(binary),
                type="stdio",allowed_origins=["chrome-extension://fbeidmbnnfknjoaancdhcghnnkmolakl/"])
with tempfile.NamedTemporaryFile(mode="w", dir=folder, delete=False) as f:
    json.dump(manifest,f)
os.replace(f.name,dest)
print(dest)
