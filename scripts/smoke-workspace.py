#!/usr/bin/env python3
import argparse
import http.server
import json
import pathlib
import sqlite3
import subprocess
import threading
import time

from gui_harness import Desktop, ROOT, wait_for
from mock_file_portal import FilePortal

parser = argparse.ArgumentParser()
parser.add_argument('--binary')
args = parser.parse_args()
requests = []


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        requests.append(payload)
        def is_resume(request):
            return any(m['content'] == 'Hello again' for m in request['messages'][-2:])

        resumed = is_resume(payload)
        if resumed:
            attempt = sum(is_resume(r) for r in requests)
            if 'reasoning_effort' in payload:
                self.send_response(400)
                self.end_headers()
                self.wfile.write(b'{"error":{"message":"Unsupported parameter reasoning_effort"}}')
                return
            assert 'reasoning_effort' not in payload
            if attempt == 2:
                self.send_response(429)
                self.send_header('Retry-After', '0')
                self.end_headers()
                return
        if payload['messages'][0]['content'].startswith('Goal & Task Planner'):
            decision = {'steps': [{'role': 'system', 'task': 'Run the workspace check',
                                   'acceptance': 'Terminal reports workspace test'}]}
        elif len(requests) <= 4:
            decision = {
                'kind': 'tool',
                'name': 'terminal.run',
                'arguments': {'argv': ['/bin/sh', '-c', f"sleep .1; echo {len(requests)}; printf 'workspace test\n'"]},
            }
        else:
            decision = {'kind': 'done', 'summary': 'Verified workspace smoke test', 'success': True}
        body = json.dumps({
            'choices': [{'message': {'content': 'Hello, the chat is still running.' if resumed else json.dumps(decision)}}],
            'usage': {'prompt_tokens': 40, 'completion_tokens': 10},
        }).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)


with http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with Desktop() as d:
            database = d.path / 'data/qyroq/qyroq.db'
            database.parent.mkdir(parents=True)
            workspace = d.path / 'work'
            workspace.mkdir()
            selected = workspace / 'opened.txt'
            selected.write_text('Native preview')
            portal_log = d.path / 'portal.json'
            with sqlite3.connect(database) as c:
                c.execute('CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)')
                c.executemany('INSERT INTO settings VALUES (?,?)', [
                    ('workspace', str(workspace)), ('native:level', '"High"'),
                    ('native:service', 'custom'), ('native:custom:model', 'workspace-test'),
                    ('native:custom:endpoint', f'http://127.0.0.1:{server.server_port}/v1'),
                ])

            def sql(query):
                with sqlite3.connect(database) as c:
                    return c.execute(query).fetchall()

            def right_click(x, y):
                d.xdo('mousemove', '--window', d.window, str(x), str(y), 'click', '3')
                time.sleep(.15)

            def clipboard_text():
                return subprocess.run(['xclip', '-selection', 'clipboard', '-o'], env=d.env,
                                      capture_output=True, timeout=2, text=True).stdout

            with FilePortal(d.env, selected, portal_log):
                startup = d.start(args.binary)
                time.sleep(.5)
                d.click(500, 747)
                d.type('discard this draft using the context menu')
                right_click(500, 747)
                d.capture(ROOT / 'output/v039-composer-menu.png')
                d.click(548, 733)
                d.type('Keyboard test first line')
                d.key('shift+Return')
                d.type('Keyboard test second line')
                assert sql('SELECT count(*) FROM messages') == [(0,)]
                d.key('Return')
                wait_for(lambda: sql("SELECT state FROM actions WHERE tool='task.start'") == [('pending',)])
                d.approve_action()
                wait_for(lambda: sql('SELECT state FROM runs') == [('completed',)], timeout=25)
                assert sql("SELECT content FROM messages WHERE role='user'") == [
                    ('Keyboard test first line\nKeyboard test second line',)
                ]
                assert sql("SELECT count(*) FROM actions WHERE tool='terminal.run' AND state='completed'") == [(3,)]
                d.capture(ROOT / 'output/v037-chat.png')
                for y in range(107, 694, 12):
                    d.click(375, y)
                    d.key('ctrl+a')
                    d.key('ctrl+c')
                    if 'Verified workspace smoke test' in clipboard_text():
                        break
                else:
                    raise AssertionError('Ctrl+C did not copy the selected assistant bubble')
                subprocess.run(['xclip', '-selection', 'clipboard'], env=d.env,
                               input=b'clipboard reset', check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                right_click(375, y)
                d.capture(ROOT / 'output/v039-bubble-menu.png')
                d.click(409, y + 16)
                wait_for(lambda: clipboard_text() == 'Verified workspace smoke test')

                d.click(1130, 152)
                time.sleep(.25)
                d.capture(ROOT / 'output/v037-review.png')
                d.click(1130, 221)
                time.sleep(.25)
                d.click(270, 235)
                d.type("draft to delete")
                d.key('ctrl+u')
                d.type("printf terminal-ok > terminal.txt")
                d.key('Return')
                wait_for(lambda: (workspace / 'terminal.txt').is_file()
                         and (workspace / 'terminal.txt').read_text() == 'terminal-ok')
                d.click(1130, 290)
                wait_for(portal_log.exists)
                d.capture(ROOT / 'output/v037-open-file.png')
                status = pathlib.Path(f'/proc/{d.process.pid}/status').read_text().splitlines()
                peak = next(int(line.split()[1]) for line in status if line.startswith('VmHWM:'))
                print(f'PASS workspace: Enter, Shift+Enter, Ctrl+C, Review→Terminal→Open File; 3 agent commands; peak RSS {peak * 1024 / 1e6:.1f} MB; startup {startup:.0f} ms')
                d.stop()
                with sqlite3.connect(database) as c:
                    session = c.execute('SELECT id FROM sessions').fetchone()[0]
                    c.executemany('INSERT INTO messages(session_id, role, content) VALUES (?, ?, ?)', [
                        (session, 'user' if index % 2 == 0 else 'assistant', f'Turn {index}: ' + 'history ' * 500)
                        for index in range(22)
                    ])
                d.start(args.binary)
                time.sleep(.5)
                d.click(500, 747)
                d.type('Hello again')
                d.key('Return')
                wait_for(lambda: sql("SELECT content FROM messages WHERE role='assistant' ORDER BY id DESC LIMIT 1") == [('Hello, the chat is still running.',)], timeout=20)
                assert sql('SELECT count(*) FROM sessions') == [(1,)]
                assert sql('SELECT count(*) FROM messages') == [(26,)]
                assert sum(isinstance(r, dict) and r["messages"][-1]["content"] == "Hello again" for r in requests) >= 3
                assert sum(len(m['content'].encode()) for m in requests[-1]['messages']) < 48 * 1024
                print('PASS chat: existing session over 64 KiB, unsupported effort fallback, rate-limit retry, plaintext answer, all messages preserved')
                time.sleep(.35)
                d.click(75, 770)
                time.sleep(.35)
                d.click(85, 216)
                time.sleep(.2)
                right_click(350, 230)
                d.capture(ROOT / 'output/v039-provider-menu.png')
                d.click(403, 270)
                right_click(350, 390)
                d.capture(ROOT / 'output/v039-endpoint-menu.png')
                d.click(405, 407)
                wait_for(lambda: clipboard_text() == 'https://api.anthropic.com/v1')
                print('PASS context menus: composer, assistant bubble, provider selector and endpoint')


    finally:
        server.shutdown()
