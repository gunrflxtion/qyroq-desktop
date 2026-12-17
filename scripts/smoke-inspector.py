"""Exercise the Linux inspector against an isolated local page. Requires Tesseract."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import subprocess
import threading
import time

from PIL import Image, ImageOps
from gui_harness import Desktop, ROOT, wait_for


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(b"<html><title>Qyroq test</title><h1>Browser verified</h1></html>")


def central_text(desktop, name):
    path = ROOT / "output" / f"{name}.png"
    desktop.capture(path)
    with Image.open(path) as image:
        middle = image.crop((225, 40, 1015, 720)).convert("L")
        data = ImageOps.autocontrast(middle.resize((1580, 1360)))
        data.save(desktop.path / "middle.png")
    return subprocess.check_output(
        ["tesseract", str(desktop.path / "middle.png"), "stdout", "--psm", "11"],
        text=True,
    ).lower()


parser = argparse.ArgumentParser()
parser.add_argument("--binary")
args = parser.parse_args()
(ROOT / "output").mkdir(exist_ok=True)
with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server, Desktop() as desktop:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    desktop.start(args.binary)
    desktop.click(1130, 382)
    time.sleep(.4)
    panel = central_text(desktop, "agent-setting")
    assert "memory" in panel and "identity" in panel, panel
    desktop.click(1130, 458)
    time.sleep(.4)
    browser = central_text(desktop, "browser-tab")
    assert "enter url" in browser, browser
    desktop.click(540, 111)
    desktop.key("ctrl+a")
    desktop.type(f"http://127.0.0.1:{server.server_port}/")
    desktop.key("Return")
    wait_for(lambda: "browser verified" in central_text(desktop, "browser-page"), timeout=20)
    server.shutdown()
    print("PASS: Agent Setting, Browser and local navigation")
