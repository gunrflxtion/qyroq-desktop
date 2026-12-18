#!/usr/bin/env python3
import http.server
import json
import sqlite3
import threading
import time

from gui_harness import Desktop, ROOT, wait_for

TOOLS = ["lsp.definition", "lsp.completion", "lsp.diagnostics"]


class Provider(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        messages = request["messages"]
        prompt = messages[0]["content"]
        if prompt.startswith("Goal & Task Planner"):
            answer = {"steps": [{"role": "system", "task": "Perform the requested lsp operation", "acceptance": "LSP works"}]}
        elif prompt.startswith("Quality verifier"):
            answer = {"kind": "done", "summary": "LSP works", "success": True}
        else:
            assert all(tool in messages[0]["content"] for tool in TOOLS)
            count = sum(message["content"].startswith("TOOL RESULT") for message in messages)
            if count < len(TOOLS):
                answer = {"kind": "tool", "name": TOOLS[count], "arguments": {
                    "path": "fixture.rs", "line": 0, "character": 3,
                }}
            else:
                result = messages[-1]["content"]
                assert "fixture diagnostic" in result, result
                answer = {"kind": "done", "summary": "LSP works", "success": True}
        body = json.dumps({
            "choices": [{"message": {"content": json.dumps(answer)}}],
            "usage": {"prompt_tokens": 40, "completion_tokens": 12},
        }).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


FIXTURE = r'''
import json
import sys

def send(message):
    body = json.dumps({"jsonrpc": "2.0", **message}).encode()
    sys.stdout.buffer.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
    sys.stdout.buffer.flush()

area = {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 5}}
while True:
    header = sys.stdin.buffer.readline()
    if not header:
        break
    length = int(header.split(b":", 1)[1])
    assert sys.stdin.buffer.readline() == b"\r\n"
    request = json.loads(sys.stdin.buffer.read(length))
    method = request["method"]
    params = request.get("params")
    if method == "initialize":
        result = {"serverInfo": {"name": "Fixture LSP"}, "capabilities": {
            "definitionProvider": True, "completionProvider": {},
        }}
    elif method == "textDocument/didOpen":
        send({"method": "textDocument/publishDiagnostics", "params": {
            "uri": params["textDocument"]["uri"],
            "diagnostics": [{"range": area, "severity": 1, "message": "fixture diagnostic"}],
        }})
        continue
    elif method == "textDocument/definition":
        result = {"uri": params["textDocument"]["uri"], "range": area}
    elif method == "textDocument/completion":
        result = [{"label": "fixture completion"}]
    elif method == "shutdown":
        result = None
    else:
        continue
    send({"id": request["id"], "result": result})
'''


with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with Desktop() as app:
            workspace = app.path / "workspace"
            workspace.mkdir()
            (workspace / "fixture.py").write_text(FIXTURE)
            (workspace / "fixture.rs").write_text("fn main() {}\n")
            database = app.path / "data/qyroq/qyroq.db"
            database.parent.mkdir(parents=True)
            with sqlite3.connect(database) as db:
                db.execute("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
                db.executemany("INSERT INTO settings VALUES (?,?)", [
                    ("workspace", str(workspace)), ("native:service", "custom"),
                    ("native:custom:model", "fixture-lsp"),
                    ("native:custom:endpoint", f"http://127.0.0.1:{server.server_port}/v1"),
                ])

            def sql(query):
                with sqlite3.connect(database) as db:
                    return db.execute(query).fetchall()

            app.start()
            time.sleep(.5)
            app.click(75, 770)
            time.sleep(.2)
            app.click(85, 301)
            time.sleep(.2)
            app.click(340, 222)
            app.type("python3")
            app.click(344, 299)
            app.key("ctrl+a")
            app.type('["./fixture.py"]')
            app.click(280, 165)
            app.click(707, 375)
            wait_for(lambda: bool(sql("SELECT value FROM settings WHERE key='lsp:stdio'")))
            config = json.loads(sql("SELECT value FROM settings WHERE key='lsp:stdio'")[0][0])
            assert config == {"enabled": True, "command": "python3", "arguments": ["./fixture.py"]}, config
            app.click(333, 375)
            time.sleep(.6)
            app.capture(ROOT / "output/v0312-lsp.png")
            app.stop()
            app.start()
            time.sleep(.5)
            app.click(500, 747)
            app.type("Check definition, completion and diagnostics")
            app.key("Return")
            wait_for(lambda: sql("SELECT state FROM actions WHERE tool='task.start'") == [("pending",)])
            app.approve_action()
            wait_for(lambda: sql("SELECT state FROM runs") == [("completed",)])
            states = sql("SELECT tool,state,output FROM actions WHERE tool NOT IN ('task.start','agent.plan') ORDER BY id")
            assert [state[:2] for state in states] == [(tool, "completed") for tool in TOOLS], states
            assert "fixture.rs" in states[0][2] and "fixture completion" in states[1][2], states
            assert sql("SELECT content FROM messages WHERE role='assistant'") == [("LSP works",)]
            print("PASS LSP GUI: setup, restart, definition, completion and push diagnostics")
    finally:
        server.shutdown()
