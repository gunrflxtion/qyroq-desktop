#!/usr/bin/env python3
import http.server
import json
import sqlite3
import threading
import time
from gui_harness import Desktop, ROOT, wait_for
from PIL import Image
from mock_file_portal import FilePortal

requests = []
target = None

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        requests.append((self.path, payload))
        last = payload['messages'][-1]['content']
        system = payload['messages'][0]['content']
        if system.startswith('Goal & Task Planner'):
            decision = {'steps': [{'role': 'builder', 'task': 'Write approved.txt', 'acceptance': 'Write verified'}]}
        elif system.startswith('Quality verifier'):
            decision = {'kind': 'done', 'summary': 'Access policy checked', 'success': True}
        elif last.startswith(('TOOL RESULT', 'Read Only:')):
            decision = {'kind': 'done', 'summary': 'Access policy checked', 'success': True}
        else:
            decision = {'kind': 'tool', 'name': 'file.write', 'arguments': {'path': str(target), 'content': 'user-approved'}}
        body = json.dumps({'choices': [{'message': {'content': json.dumps(decision)}}], 'usage': {'prompt_tokens': 100, 'completion_tokens': 20}}).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
url = f'http://127.0.0.1:{server.server_port}'
try:
    with Desktop() as d:
        workspace = d.path / 'project'
        workspace.mkdir()
        target = workspace / 'approved.txt'
        database = d.path / 'data/qyroq/qyroq.db'
        database.parent.mkdir(parents=True)
        profiles = [{'id': i, 'service': 'Custom', 'endpoint': f'{url}/{i}/v1', 'model': f'mock-access-{i}', 'models': [f'mock-access-{i}']} for i in [1, 2]]
        with sqlite3.connect(database) as c:
            c.execute('CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)')
            c.executemany('INSERT INTO settings VALUES (?,?)', [('workspace', str(workspace)), ('native:profiles', json.dumps(profiles)), ('native:profile', '1')])

        def sql(query):
            with sqlite3.connect(database) as c:
                return c.execute(query).fetchall()

        def saved():
            return json.loads(sql("SELECT value FROM settings WHERE key='native:profiles'")[0][0])

        def field(x, y, value):
            d.click(x, y)
            d.key('ctrl+a')
            d.type(value)

        def access(mode, y):
            d.click(325, 802)
            time.sleep(.1)
            d.click(340, y)
            wait_for(lambda: sql("SELECT value FROM settings WHERE key='native:access'") == [(json.dumps(mode, separators=(',', ':')),)])

        def send():
            before = sql('SELECT count(*) FROM runs')[0][0]
            d.click(500, 751)
            d.type('Test access policy')
            d.key('ctrl+Return')
            wait_for(lambda: sql('SELECT count(*) FROM runs')[0][0] > before)

        def complete():
            wait_for(lambda: sql('SELECT state FROM runs ORDER BY id DESC LIMIT 1') == [('completed',)])

        selected = workspace / 'opened-file.rs'
        selected.write_text('fn main() { println!("opened-native-file"); }')
        portal_log = d.path / 'portal.json'
        with FilePortal(d.env, selected, portal_log):
            d.start()
            time.sleep(.7)
            d.capture(ROOT / 'output/controls-sidebar.png')
            d.click(325, 802)
            time.sleep(.2)
            d.capture(ROOT / 'output/controls-access-menu.png')
            d.key('Escape')
            access('ReadOnly', 763)
            send()
            d.approve_action()
            wait_for(lambda: sql("SELECT state FROM runs") == [("failed",)])
            assert not target.exists()
            assert sql("SELECT count(*) FROM actions WHERE state='denied'") == [(1,)]
            target = workspace / 'ask-approved.txt'
            access('Ask', 735)
            send()
            time.sleep(.8)
            assert not target.exists()
            assert sql('SELECT state FROM runs ORDER BY id DESC LIMIT 1') == [('running',)]
            d.capture(ROOT / 'output/controls-permission.png')
            d.approve_action()
            complete()
            assert target.read_text() == 'user-approved'
            target.unlink()
            send()
            time.sleep(.6)
            d.approve_action(False)
            wait_for(lambda: sql('SELECT state FROM runs ORDER BY id DESC LIMIT 1') == [('failed',)])
            assert not target.exists()
            access('Full', 705)
            d.click(1130, 152)
            time.sleep(.4)
            d.capture(ROOT / 'output/controls-review.png')
            d.click(994, 191)
            d.click(1130, 221)
            time.sleep(.2)
            d.click(500, 310)
            d.type("printf 'terminal-native-ok' > terminal-proof.txt; cat terminal-proof.txt")
            d.key('Return')
            wait_for(lambda: (workspace / 'terminal-proof.txt').exists())
            assert (workspace / 'terminal-proof.txt').read_text() == 'terminal-native-ok'
            time.sleep(.3)
            d.capture(ROOT / 'output/controls-terminal.png')
            d.click(994, 191)
            d.click(1130, 290)
            wait_for(portal_log.exists)
            time.sleep(.4)
            assert json.loads(portal_log.read_text()) == {'title': 'Open File', 'folder': str(workspace)}
            d.capture(ROOT / 'output/controls-open-file.png')
            d.click(994, 191)
            d.click(75, 781)
            d.click(90, 216)
            time.sleep(.2)
            d.capture(ROOT / 'output/controls-providers.png')
            picture = Image.open(ROOT / 'output/controls-providers.png').convert('RGB')
            for y in [234, 312]:
                assert picture.getpixel((259, y)) != picture.getpixel((260, y))
                assert picture.getpixel((739, y)) != picture.getpixel((740, y))
            d.click(629, 655)
            d.capture(ROOT / 'output/controls-provider-edit.png')
            field(500, 542, 'first-edited')
            d.click(500, 503)
            d.click(845, 620)
            wait_for(lambda: saved()[0]['model'] == 'first-edited')
            assert saved()[1]['model'] == 'mock-access-2'
            field(450, 390, f'{url}/third/v1')
            field(450, 468, 'third-provider')
            d.click(450, 428)
            d.click(706, 516)
            wait_for(lambda: len(saved()) == 3)
            assert saved()[0]['model'] == 'first-edited'
            assert saved()[1]['endpoint'] == f'{url}/2/v1'
            d.capture(ROOT / 'output/controls-provider-list.png')
            d.click(80, 67)
            d.click(880, 802)
            time.sleep(.2)
            d.capture(ROOT / 'output/controls-all-models.png')
            d.click(750, 600)
            wait_for(lambda: sql("SELECT value FROM settings WHERE key='native:profile'") == [('2',)])
            send()
            d.approve_action()
            complete()
            assert requests[-1][0] == '/2/v1/chat/completions'
            d.stop()
            d.start()
            assert len(saved()) == 3
            assert sql("SELECT value FROM settings WHERE key='native:profile'") == [('2',)]
            assert 'qyroq-local-test-key' not in str(sql('SELECT * FROM settings'))
            print('PASS: Read Only blocked write; Ask waited for Allow/Deny; Review/Terminal/Open File via native portal; full-width API key; Add/Edit/restore three providers; models from all profiles; no key in SQLite')
finally:
    server.shutdown()
    server.server_close()
