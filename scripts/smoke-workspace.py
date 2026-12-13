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
        if len(requests) <= 8:
            decision = {
                'kind': 'tool',
                'name': 'terminal.run',
                'arguments': {'argv': ['/bin/sh', '-c', "sleep .1; printf 'workspace test\n'"]},
            }
        else:
            decision = {'kind': 'done', 'summary': 'Verified workspace smoke test', 'success': True}
        body = json.dumps({
            'choices': [{'message': {'content': json.dumps(decision)}}],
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

            with FilePortal(d.env, selected, portal_log):
                startup = d.start(args.binary)
                time.sleep(.5)
                d.click(500, 747)
                d.type('Keyboard test first line')
                d.key('shift+Return')
                d.type('Keyboard test second line')
                assert sql('SELECT count(*) FROM messages') == [(0,)]
                d.key('Return')
                wait_for(lambda: sql('SELECT state FROM runs') == [('completed',)], timeout=25)
                assert sql("SELECT content FROM messages WHERE role='user'") == [
                    ('Keyboard test first line\nKeyboard test second line',)
                ]
                assert sql("SELECT count(*) FROM actions WHERE state='completed'") == [(8,)]
                d.capture(ROOT / 'output/v037-chat.png')
                for y in range(107, 694, 12):
                    d.click(375, y)
                    d.key('ctrl+a')
                    d.key('ctrl+c')
                    copy = subprocess.run(['xclip', '-selection', 'clipboard', '-o'], env=d.env,
                                          capture_output=True, timeout=2, text=True)
                    if 'Verified workspace smoke test' in copy.stdout:
                        break
                else:
                    raise AssertionError('Ctrl+C did not copy the selected assistant bubble')
                d.click(1130, 152)
                time.sleep(.25)
                d.capture(ROOT / 'output/v037-review.png')
                d.click(1130, 221)
                time.sleep(.25)
                d.click(270, 135)
                d.key('ctrl+End')
                d.type("printf terminal-ok > terminal.txt")
                d.key('Return')
                wait_for(lambda: (workspace / 'terminal.txt').is_file())
                assert (workspace / 'terminal.txt').read_text() == 'terminal-ok'
                d.click(1130, 290)
                wait_for(portal_log.exists)
                d.capture(ROOT / 'output/v037-open-file.png')
                status = pathlib.Path(f'/proc/{d.process.pid}/status').read_text().splitlines()
                peak = next(int(line.split()[1]) for line in status if line.startswith('VmHWM:'))
                print(f'PASS workspace: Enter, Shift+Enter, Ctrl+C, Review→Terminal→Open File; 8 agent commands; peak RSS {peak * 1024 / 1e6:.1f} MB; startup {startup:.0f} ms')
    finally:
        server.shutdown()
