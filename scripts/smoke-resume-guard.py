#!/usr/bin/env python3
import os
import http.server
import json
import sqlite3
import threading
import time

from gui_harness import Desktop, ROOT, wait_for

read_journal = threading.Event()

class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        assert any(message['content'] == 'Recovery fixture' for message in payload['messages'])
        if 'Continue the previous attempt' in payload['messages'][0]['content']:
            journal = next(message['content'] for message in payload['messages']
                           if message['content'].startswith("Previous attempt's action journal"))
            assert '"state":"cancelled"' in journal and '"path":"planned.txt"' in journal, journal
            read_journal.set()
        if payload['messages'][-1]['content'].startswith('TOOL RESULT'):
            decision = {'kind': 'done', 'success': True, 'summary': 'RESUME VERIFIED'}
        else:
            decision = {'kind': 'tool', 'name': 'file.write',
                        'arguments': {'path': 'planned.txt', 'content': 'newly approved'}}
        answer = json.dumps({'choices': [{'message': {'content': json.dumps(decision)}}],
                             'usage': {'prompt_tokens': 20, 'completion_tokens': 10}}).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)

with http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model) as server, Desktop() as d:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    db = d.path / 'data/qyroq/qyroq.db'
    db.parent.mkdir(parents=True)
    workspace = d.path / 'work'
    workspace.mkdir()
    with sqlite3.connect(db) as con:
        con.execute('CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)')
        con.executemany('INSERT INTO settings VALUES (?,?)', [
            ('workspace', str(workspace)),
            ('native:service', 'custom'),
            ('native:custom:model', 'fixture'),
            ('native:custom:endpoint', f'http://127.0.0.1:{server.server_port}/v1'),
        ])

    def sql(stmt):
        with sqlite3.connect(db) as con:
            return con.execute(stmt).fetchall()

    try:
        d.start(os.environ.get('QYROQ_BINARY', ROOT / 'target/debug/qyroq'))
        d.click(500, 747)
        d.type('Recovery fixture')
        d.key('Return')
        wait_for(lambda: sql('SELECT state FROM actions') == [('pending',)])
        d.process.kill()
        d.process.wait(timeout=5)
        assert not (workspace / 'planned.txt').exists()
        d.start(os.environ.get('QYROQ_BINARY', ROOT / 'target/debug/qyroq'))
        wait_for(lambda: sql('SELECT state FROM runs') == [('interrupted',)])
        assert sql('SELECT state FROM actions') == [('cancelled',)]
        time.sleep(.3)
        d.click(300, 220)
        wait_for(lambda: sql('SELECT state FROM actions ORDER BY id') == [('cancelled',), ('pending',)])
        assert read_journal.is_set()
        assert not (workspace / 'planned.txt').exists()
        d.approve_action()
        wait_for(lambda: sql('SELECT state FROM runs ORDER BY id') == [('interrupted',), ('completed',)])
        assert (workspace / 'planned.txt').read_text() == 'newly approved'
        assert sql("SELECT count(*) FROM messages WHERE role='user'") == [(1,)]
        print('PASS: reopening preserved the original goal, workspace and action journal; resume required a fresh approval.')
    finally:
        server.shutdown()
