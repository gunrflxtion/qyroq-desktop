#!/usr/bin/env python3
import base64
import http.server
import json
import sqlite3
import threading
import time

from PIL import Image
from gui_harness import Desktop, ROOT, wait_for
from mock_file_portal import FilePortal

requests = []


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        requests.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        answer = b'{"choices":[{"message":{"content":"Image inspected"}}],"usage":{"prompt_tokens":10,"completion_tokens":5}}'
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)


with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Model) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with Desktop() as app:
            workspace = app.path / "work"
            workspace.mkdir()
            selected = workspace / "example.png"
            Image.new("RGB", (16, 16), color="blue").save(selected)
            database = app.path / "data/qyroq/qyroq.db"
            database.parent.mkdir(parents=True)
            with sqlite3.connect(database) as db:
                db.execute("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
                db.executemany("INSERT INTO settings VALUES (?,?)", [
                    ("workspace", str(workspace)), ("native:service", "custom"),
                    ("native:custom:model", "fixture-vision"),
                    ("native:custom:endpoint", f"http://127.0.0.1:{server.server_port}/v1"),
                ])

            def sql(query):
                with sqlite3.connect(database) as db:
                    return db.execute(query).fetchall()

            chooser = app.path / "chooser.json"
            with FilePortal(app.env, selected, chooser):
                app.start()
                time.sleep(.5)
                app.click(264, 801)
                wait_for(chooser.exists)
                time.sleep(.35)
                app.capture(ROOT / "output/v0313-image-chip.png")
                app.click(964, 802)
                wait_for(lambda: sql("SELECT state FROM runs") == [("completed",)])
                content = requests[0]["messages"][-1]["content"]
                assert "[Image attached: example.png]" in content[0]["text"], content[0]
                assert content[1]["type"] == "image_url"
                assert content[1]["image_url"]["url"] == (
                    "data:image/png;base64," + base64.b64encode(selected.read_bytes()).decode()
                )
                app.click(500, 747)
                app.type("Hello again")
                app.key("Return")
                wait_for(lambda: sql("SELECT state FROM runs") == [("completed",), ("completed",)])
                assert requests[-1]["messages"][-1]["content"] == "Hello again"
                assert all(isinstance(msg["content"], str) for msg in requests[-1]["messages"])
                assert "base64," not in str(sql("SELECT content FROM messages"))
                print("PASS image attachments: native picker, image-only send, exact image bytes, turn-scoped upload")
    finally:
        server.shutdown()
