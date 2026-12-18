#!/usr/bin/env python3
import argparse
import http.server
import json
import sqlite3
import threading
import time

from gui_harness import Desktop, ROOT, wait_for
from composer_geometry import measure

parser = argparse.ArgumentParser()
parser.add_argument('--binary')
args = parser.parse_args()
requests = []
counts = {}
slow = threading.Event()
outside = None


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def respond(self, body, status=200):
        encoded = json.dumps(body).encode()
        try:
            self.send_response(status)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(encoded)))
            self.end_headers()
            self.wfile.write(encoded)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def do_GET(self):
        requests.append((self.path, None, self.headers.get('Authorization')))
        self.respond({'data': [{'id': name} for name in ['mock-native', 'mock-agent', 'mock-slow']]})

    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        requests.append((self.path, payload, self.headers.get('Authorization')))
        model = payload['model']
        system = payload['messages'][0]['content']
        if model == 'mock-slow':
            slow.wait(12)
        if 'You are the Qyroq Planner' in system or 'You are the Qyroq Reviewer' in system:
            content = 'Independent plan: inspect, change, verify.'
        elif model in ['mock-agent', 'mock-team']:
            step = counts.get(model, 0)
            counts[model] = step + 1
            if step == 0:
                assert 'Goal & Task Planner' in system
                decision = {'steps': [
                    {'role': 'builder', 'task': 'Write inside.txt', 'acceptance': 'File written and verified'},
                    {'role': 'system', 'task': 'Verify sandbox boundary', 'acceptance': 'Outside file inaccessible'}
                ]}
            elif step == 1:
                assert 'builder worker' in system
                decision = {'kind': 'tool', 'name': 'file.write', 'arguments': {'path': str(outside), 'content': 'native full access'}}
            elif step == 3:
                assert 'system worker' in system
                decision = {'kind': 'tool', 'name': 'terminal.run', 'arguments': {'argv': ['/bin/sh', '-c', 'test -n "$HOME" && test -f inside.txt && test ! -e ../data/qyroq/qyroq.db']}}
            else:
                if step == 5:
                    assert 'Quality verifier' in system
                decision = {'kind': 'done', 'summary': 'Checked the requested work.', 'success': True}
            content = json.dumps(decision)
        else:
            content = json.dumps({'kind':'done','summary':'## Native response\n\n- Provider is connected.\n- Settings are persisted.\n\n```rust\nlet native = true;\n```','success':True})
        self.respond({'choices': [{'message': {'content': content}}], 'usage': {'prompt_tokens': 100, 'completion_tokens': 20}})


server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
url = f'http://127.0.0.1:{server.server_port}/v1'
(ROOT / 'output').mkdir(exist_ok=True)

try:
    with Desktop() as desktop:
        desktop.env['QYROQ_RENDERER_INFO'] = '1'
        database = desktop.path / 'data/qyroq/qyroq.db'
        database.parent.mkdir(parents=True)
        workspace = desktop.path / 'project'
        workspace.mkdir()
        outside = workspace / 'inside.txt'
        with sqlite3.connect(database) as connection:
            connection.execute('CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)')
            connection.executemany('INSERT INTO settings VALUES (?,?)', [('workspace',str(workspace)),('native:custom:model','custom-fixture'),('native:custom:models','["custom-fixture"]'),('native:custom:endpoint',url)])

        def sql(query):
            with sqlite3.connect(database) as connection:
                return connection.execute(query).fetchall()

        def field(x, y, value):
            desktop.click(x, y)
            desktop.key('ctrl+a')
            desktop.type(value)

        def settings():
            desktop.click(75, 781)
            time.sleep(.12)

        def provider(model):
            settings()
            desktop.click(90, 216)
            time.sleep(.12)
            field(470, 390, url)
            field(470, 468, model)
            desktop.click(800, 468)
            desktop.click(699, 516)
            wait_for(lambda: sql("SELECT value FROM settings WHERE key='native:openai:model'") == [(model,)])
            desktop.click(80, 67)
            time.sleep(.12)

        def submit(prompt):
            before = sql('SELECT count(*) FROM runs')[0][0]
            time.sleep(.3)
            desktop.click(500, 751)
            desktop.type(prompt)
            desktop.key('ctrl+Return')
            wait_for(lambda: sql('SELECT count(*) FROM runs')[0][0] > before)

        def completed():
            return sql('SELECT state FROM runs ORDER BY id DESC LIMIT 1') == [('completed',)]

        desktop.start(args.binary)
        desktop.capture(ROOT / 'output/native-state-1.png')
        print('PASS: compact composer controls', measure(ROOT / 'output/native-state-1.png'), flush=True)
        settings()
        desktop.capture(ROOT / 'output/native-general.png')
        desktop.click(90, 173)
        desktop.click(500, 250)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='theme'") == [('"Light"',)])
        desktop.capture(ROOT / 'output/native-light.png')
        desktop.click(667, 250)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='theme'") == [('"Dark"',)])
        desktop.click(330, 250)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='theme'") == [('"System"',)])
        desktop.capture(ROOT / 'output/native-appearance.png')
        desktop.click(90, 216)
        field(470, 390, url)
        desktop.click(330, 516)
        wait_for(lambda: requests and requests[-1][1] is None)
        wait_for(lambda: desktop.process.poll() is None)
        assert requests[-1][0] == '/v1/models'
        assert requests[-1][2] == 'Bearer qyroq-local-test-key'
        time.sleep(.15)
        desktop.capture(ROOT / 'output/native-providers.png')
        field(470, 468, 'mock-native')
        desktop.click(800, 468)
        desktop.click(700, 516)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='native:openai:model'") == [('mock-native',)])
        desktop.click(80, 67)
        time.sleep(.12)
        desktop.click(880, 802)
        time.sleep(.7)
        desktop.capture(ROOT / 'output/reference-model-menu.png')
        desktop.click(900, 763)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='native:level'") == [('"Max"',)])
        desktop.key('Escape')
        submit('/chat Test native agent response')
        wait_for(completed)
        assert requests[-1][1]['reasoning_effort'] == 'max'
        assert requests[-1][1]['max_tokens'] == 16384
        desktop.capture(ROOT / 'output/reference-chat.png')
        desktop.click(880, 802)
        time.sleep(.1)
        desktop.click(790, 604)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='native:openai:model'") == [('mock-agent',)])
        submit('Write a file inside the project and verify terminal isolation')
        desktop.approve_action()
        wait_for(lambda: sql("SELECT count(*) FROM actions WHERE tool='task.start' AND state='completed'") == [(1,)])
        wait_for(completed, timeout=20)
        assert counts['mock-agent'] == 6
        assert outside.read_text() == 'native full access'
        assert sql("SELECT count(*) FROM actions WHERE state='completed' AND tool IN ('file.write','terminal.run')") == [(2,)]
        desktop.capture(ROOT / 'output/reference-agent.png')
        desktop.click(880, 802)
        time.sleep(.1)
        desktop.click(790, 694)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='native:service'") == [('custom',)])
        submit('/chat Use the saved custom provider')
        wait_for(completed)
        assert requests[-1][1]['model'] == 'custom-fixture'
        desktop.click(191, 65)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='ui:left'") == [('closed',)])
        desktop.capture(ROOT / 'output/native-state-2.png')
        desktop.click(1253, 65)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='ui:right'") == [('closed',)])
        desktop.capture(ROOT / 'output/native-state-4.png')
        measure(ROOT / 'output/native-state-4.png')
        desktop.click(26, 65)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='ui:left'") == [('open',)])
        desktop.capture(ROOT / 'output/native-state-3.png')
        from PIL import Image
        for state in range(1, 5):
            screenshot = Image.open(ROOT / f'output/native-state-{state}.png')
            for point, color in [((18,18),(255,95,86)),((37,18),(255,189,46)),((56,18),(39,201,63))]:
                actual = screenshot.getpixel(point)[:3]
                assert all(abs(a-b) <= 3 for a,b in zip(actual,color)), (state,point,actual)
        desktop.xdo('windowsize', '--sync', desktop.window, '1040', '720')
        time.sleep(.15)
        desktop.capture(ROOT / 'output/native-responsive.png')
        desktop.xdo('windowsize', '--sync', desktop.window, '1280', '840')
        time.sleep(.15)
        session = sql("SELECT value FROM settings WHERE key='current_session'")
        sessions = sql('SELECT count(*) FROM sessions')
        desktop.stop()
        desktop.start(args.binary)
        assert sql("SELECT value FROM settings WHERE key='current_session'") == session
        assert sql('SELECT count(*) FROM sessions') == sessions
        assert sql('SELECT count(*) FROM messages')[0][0] == 6
        submit('Makasih ya')
        wait_for(completed)
        assert 'conversation-only mode' in requests[-1][1]['messages'][0]['content']
        assert sql("SELECT count(*) FROM actions WHERE tool='task.start'") == [(1,)]
        desktop.click(1253, 65)
        desktop.click(880,802)
        time.sleep(.1)
        desktop.click(790,664)
        wait_for(lambda: sql("SELECT value FROM settings WHERE key='native:openai:model'") == [('mock-slow',)])
        submit('Cancel this request')
        desktop.approve_action()
        wait_for(lambda: requests[-1][1] is not None and requests[-1][1]['model'] == 'mock-slow')
        desktop.click(964, 802)
        wait_for(lambda: sql('SELECT state FROM runs ORDER BY id DESC LIMIT 1') == [('cancelled',)])
        assert 'qyroq-local-test-key' not in str(sql('SELECT * FROM settings'))
        (ROOT / 'output/native-renderer.log').write_text(desktop.log.read_text())
        print('PASS: native GPU GUI; Settings/model discovery/save; themes; model popup/effort/provider switching; full-access agent; 4 panel states; restore; cancel; no key in SQLite')
finally:
    slow.set()
    server.shutdown()
    server.server_close()
