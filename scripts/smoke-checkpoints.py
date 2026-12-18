#!/usr/bin/env python3
import http.server
import json
import sqlite3
import threading
import time

from gui_harness import Desktop, ROOT, wait_for


class Provider(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        prompt = request["messages"][0]["content"]
        if prompt.startswith("Goal & Task Planner"):
            answer = {"steps": [{"role": "builder", "task": "Perform the requested checkpoints operation", "acceptance": "Updated note"}]}
        elif prompt.startswith("Quality verifier"):
            answer = {"kind": "done", "summary": "Updated note", "success": True}
        else:
            if any(message["content"].startswith("TOOL RESULT") for message in request["messages"]):
                answer = {"kind": "done", "summary": "Updated note", "success": True}
            else:
                answer = {"kind": "tool", "name": "file.patch", "arguments": {
                    "path": "note.txt", "old": "before", "new": "after",
                }}
        body = json.dumps({"choices": [{"message": {"content": json.dumps(answer)}}]}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with Desktop() as app:
            workspace = app.path / "workspace"
            workspace.mkdir()
            note = workspace / "note.txt"
            note.write_text("before\n")
            database = app.path / "data/qyroq/qyroq.db"
            database.parent.mkdir(parents=True)
            with sqlite3.connect(database) as db:
                db.execute("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
                db.executemany("INSERT INTO settings VALUES (?,?)", [
                    ("workspace", str(workspace)), ("native:service", "custom"),
                    ("native:custom:model", "fixture-checkpoints"),
                    ("native:custom:endpoint", f"http://127.0.0.1:{server.server_port}/v1"),
                ])

            def sql(query):
                with sqlite3.connect(database) as db:
                    return db.execute(query).fetchall()

            app.start()
            time.sleep(.5)
            app.click(500, 747)
            app.type("Replace before with after in note.txt using file.patch")
            app.key("Return")
            wait_for(lambda: sql("SELECT state FROM actions") == [("pending",)])
            time.sleep(.15)
            app.approve_action()
            wait_for(lambda: sql("SELECT state FROM runs") == [("completed",)])
            action_query = "SELECT tool,state FROM actions WHERE tool NOT IN ('task.start','agent.plan') ORDER BY id"
            assert sql(action_query) == [("file.patch", "completed")]
            assert note.read_text() == "after\n"
            app.stop()
            app.start()
            time.sleep(.5)
            app.click(1120, 151)
            time.sleep(.25)
            app.click(334, 162)
            app.capture(ROOT / "output/v0314-checkpoints.png")
            app.click(960, 247)
            assert note.read_text() == "after\n"
            app.capture(ROOT / "output/v0314-checkpoints-confirm.png")
            app.click(960, 283)
            wait_for(lambda: sql(action_query) == [
                ("file.patch", "restored"), ("checkpoint.restore", "completed"),
            ])
            assert note.read_text() == "before\n"
            print("PASS GUI: checkpoint persists after restart and restores after confirmation")
    finally:
        server.shutdown()
