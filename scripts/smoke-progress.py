"""Desktop regression for an empty OpenAI-compatible response after PDF creation."""
import http.server
import json
import os
import sqlite3
import threading
import time
from pathlib import Path

from gui_harness import Desktop, ROOT, wait_for

requests = []


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        system = payload["messages"][0]["content"]
        if "Qyroq Planner" in system or "Qyroq Reviewer" in system:
            content = "Use the local fixture only."
        else:
            requests.append(payload)
            count = len(requests)
            if os.environ.get("QYROQ_TEST_REPEAT"):
                if count <= 3:
                    content = json.dumps(dict(kind="tool", name="terminal.run", arguments=dict(argv=["/usr/bin/false"])))
                elif count == 4:
                    assert "Duplicate terminal command skipped" in str(payload)
                    assert "Use report.pdf next" in system
                    content = json.dumps(dict(kind="tool", name="report.pdf", arguments=dict(path="crypto.pdf", content="Bitcoin - simulasi. Data pasar tidak tersedia.")))
                else:
                    time.sleep(1)
                    content = json.dumps(dict(kind="done", success=True, summary="PDF simulasi tersimpan di crypto.pdf. Data pasar tidak tersedia."))
            elif count == 1:
                content = json.dumps(dict(kind="tool", name="file.read", arguments=dict(path="ihsg.txt")))
            elif count == 2:
                content = json.dumps(dict(kind="tool", name="report.pdf", arguments=dict(path="ihsg.pdf", content="IHSG - data simulasi")))
            elif count in (3, 4):
                time.sleep(1.5)
                content = None
            else:
                content = json.dumps(dict(kind="done", success=True, summary="Laporan simulasi IHSG tersimpan di ihsg.pdf."))
        body = json.dumps({"choices": [{"message": {"content": content}, "finish_reason": "stop"}]}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Model) as server, Desktop() as app:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    db = app.path / "data/qyroq/qyroq.db"
    db.parent.mkdir(parents=True)
    work = app.path / "workspace"
    work.mkdir()
    (work / "ihsg.txt").write_text("IHSG - data simulasi")
    with sqlite3.connect(db) as conn:
        conn.execute("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
        conn.executemany("INSERT INTO settings VALUES (?,?)", [
            ("workspace", str(work)), ("native:service", "custom"),
            ("native:custom:model", "progress-test"),
            ("native:custom:endpoint", f"http://127.0.0.1:{server.server_port}/v1"),
        ])

    def sql(query):
        with sqlite3.connect(db) as connection:
            return connection.execute(query).fetchall()

    def capture(name):
        if directory := os.environ.get("QYROQ_SMOKE_OUTPUT"):
            from PIL import ImageGrab
            Path(directory).mkdir(parents=True, exist_ok=True)
            ImageGrab.grab(xdisplay=app.env["DISPLAY"]).save(Path(directory) / (name + ".png"))

    app.start(os.environ.get("QYROQ_BINARY", ROOT / "target/debug/qyroq"))
    time.sleep(.7)
    app.click(500, 747)
    if os.environ.get("QYROQ_TEST_REPEAT"):
        app.type("info crypto hari ini dan kenapa bitcoin turun buat pdf dari data simulasi")
        app.key("Return")
        wait_for(lambda: sql("SELECT id FROM actions WHERE state='pending'"))
        time.sleep(.4)
        app.approve_action(always=True)
        wait_for(lambda: len(requests) == 5)
        time.sleep(.3)
        capture("crypto-progress")
        wait_for(lambda: sql("SELECT state FROM runs") == [("completed",)])
        time.sleep(.4)
        capture("crypto-done")
        assert sql("SELECT tool FROM actions ORDER BY id") == [("terminal.run",), ("terminal.run",), ("report.pdf",)]
        assert (work / "crypto.pdf").read_bytes().startswith(b"%PDF-")
        print("PASS: one Always Allow, duplicate skipped, PDF saved")
    else:
        app.type("Baca ihsg.txt lalu buat PDF IHSG dari data simulasi")
        app.key("Return")
        for _ in range(2):
            wait_for(lambda: len(requests) >= 3 or sql("SELECT id FROM actions WHERE state='pending'"))
            if len(requests) >= 3:
                break
            pending = sql("SELECT id,tool FROM actions WHERE state='pending'")
            if pending:
                index, tool = pending[0]
                assert tool in ("file.read", "report.pdf")
                time.sleep(.3)
                app.approve_action()
                wait_for(lambda: sql(f"SELECT state FROM actions WHERE id={index}") == [("completed",)])
        wait_for(lambda: len(requests) >= 3)
        time.sleep(.45)
        capture("progress")
        wait_for(lambda: len(requests) >= 4)
        time.sleep(.25)
        capture("retry")
        wait_for(lambda: sql("SELECT state FROM runs") == [("completed",)])
        time.sleep(.4)
        capture("done")
        assert len(requests) == 5
        assert sql("SELECT tool,state FROM actions ORDER BY id") == [("file.read", "completed"), ("report.pdf", "completed")]
        assert (work / "ihsg.pdf").read_bytes().startswith(b"%PDF-")
        print("PASS: two empty replies, one PDF, completed")
    server.shutdown()
