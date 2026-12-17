"""Exercise the Linux inspector against an isolated local page. Requires Tesseract."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import subprocess
import threading
import time

from PIL import Image, ImageOps
from gui_harness import Desktop, ROOT, wait_for


events = set()


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        events.add(self.path)
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(b"""<html><title>Qyroq test</title><body style="height:3000px">
            <h1>Browser verified</h1>
            <button style="position:absolute;left:10%;top:28%;width:30%;height:20%"
              onclick="this.textContent='Click verified';fetch('/clicked')">Click here</button>
            <script>
            document.onmousemove=e=>{if(e.buttons===1 && e.clientX>innerWidth*.6)fetch('/dragged')};
            window.onscroll=()=>{if(scrollY>0)fetch('/scrolled')};
            </script></body></html>""")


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
    desktop.click(430, 325)
    wait_for(lambda: "/clicked" in events)
    wait_for(lambda: "click verified" in central_text(desktop, "browser-click"))
    desktop.xdo("mousemove", "--window", desktop.window, "550", "420",
                "sleep", "0.1", "mousedown", "1", "sleep", "0.1", "mousemove", "--window", desktop.window, "840", "420",
                "sleep", "0.1", "mouseup", "1")
    wait_for(lambda: "/dragged" in events)
    time.sleep(.5)
    desktop.xdo("click", "5")
    wait_for(lambda: "/scrolled" in events)
    server.shutdown()
    print("PASS: Agent Setting, Browser local navigation, click, drag and scroll")
