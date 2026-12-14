#!/usr/bin/env python3
import http.server
import json
import sqlite3
import threading
import time

from gui_harness import Desktop, ROOT, wait_for


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        messages = payload["messages"]
        system = messages[0]["content"]
        last = messages[-1]["content"]
        if "Local MCP tools are available" not in system:
            decision = {"kind": "done", "summary": "MCP unavailable", "success": False}
        elif '"name":"fixture_echo"' in last:
            decision = {
                "kind": "tool", "name": "mcp.call",
                "arguments": {"tool": "fixture_echo", "arguments": {"text": "MCP works"}},
            }
        elif '"text":"MCP works"' in last:
            decision = {"kind": "done", "summary": "MCP works", "success": True}
        else:
            decision = {"kind": "tool", "name": "mcp.list", "arguments": {}}
        body = json.dumps({
            "choices": [{"message": {"content": json.dumps(decision)}}],
            "usage": {"prompt_tokens": 40, "completion_tokens": 10},
        }).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


SERVER = '''
import json
for line in __import__("sys").stdin:
    request = json.loads(line)
    if "id" not in request:
        continue
    method = request["method"]
    if method == "initialize":
        result = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}}
    elif method == "tools/list":
        result = {"tools": [{"name": "fixture_echo", "inputSchema": {"type": "object"}}]}
    elif method == "tools/call":
        result = {"content": [{"type": "text", "text": request["params"]["arguments"]["text"]}]}
    else:
        result = {}
    print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)
'''


with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Model) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with Desktop() as app:
            workspace = app.path / "work"
            workspace.mkdir()
            (workspace / "fixture.py").write_text(SERVER)
            database = app.path / "data/qyroq/qyroq.db"
            database.parent.mkdir(parents=True)
            with sqlite3.connect(database) as db:
                db.execute("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
                db.executemany("INSERT INTO settings VALUES (?,?)", [
                    ("workspace", str(workspace)), ("native:service", "custom"),
                    ("native:custom:model", "mcp-test"),
                    ("native:custom:endpoint", f"http://127.0.0.1:{server.server_port}/v1"),
                ])

            def sql(statement):
                with sqlite3.connect(database) as db:
                    return db.execute(statement).fetchall()

            app.start()
            time.sleep(.5)
            app.click(75, 770)
            time.sleep(.2)
            app.click(85, 259)
            time.sleep(.2)
            app.capture(ROOT / "output/v0311-mcp.png")
            app.click(340, 222)
            app.type("python3")
            app.click(344, 299)
            app.key("ctrl+a")
            app.type('["./fixture.py"]')
            app.click(280, 165)
            app.click(707, 375)
            wait_for(lambda: bool(sql("SELECT value FROM settings WHERE key='mcp:stdio'")))
            config = json.loads(sql("SELECT value FROM settings WHERE key='mcp:stdio'")[0][0])
            assert config == {"enabled": True, "command": "python3", "arguments": ["./fixture.py"]}, config
            app.click(333, 375)
            time.sleep(.6)
            app.capture(ROOT / "output/v0311-mcp-connected.png")
            app.stop()
            app.start()
            time.sleep(.5)
            app.click(500, 747)
            app.type("Use the fixture MCP tool")
            app.key("Return")
            wait_for(lambda: sql("SELECT state FROM runs") == [("completed",)])
            assert sql("SELECT tool,state FROM actions ORDER BY id") == [
                ("mcp.list", "completed"), ("mcp.call", "completed"),
            ]
            assert sql("SELECT content FROM messages WHERE role='assistant'") == [("MCP works",)]
            print("PASS MCP GUI: saved and restored configuration, announced tools to the agent, discovered and called a real stdio tool")
    finally:
        server.shutdown()
