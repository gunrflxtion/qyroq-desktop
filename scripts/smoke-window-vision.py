#!/usr/bin/env python3
"""Exercise a second desktop app on an isolated display and D-Bus session."""
import os
from pathlib import Path
import http.server
import json
import sqlite3
import subprocess
import threading
import time

from gui_harness import Desktop, ROOT, wait_for


FIXTURE = """
import sys
import gi
gi.require_version('Gtk', '3.0')
from gi.repository import GLib, Gtk
from pathlib import Path
GLib.set_prgname('TelegramDesktop')
GLib.set_application_name('TelegramDesktop')
workspace = Path(sys.argv[1])
window = Gtk.Window(title='Fixture inbox')
window.set_default_size(440, 240)
window.move(810, 55)
window.set_border_width(18)
box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=5)
draft = Gtk.Entry()
draft.get_accessible().set_name('Message draft')
inbox = Gtk.Entry()
inbox.set_editable(False)
inbox.get_accessible().set_name('Incoming')
inbox.set_text('Rina: Rapat besok jam 10 bisa?')
box.pack_start(Gtk.Label(label='Chat lokal - simulasi GTK'), False, False, 0)
box.pack_start(inbox, False, False, 0)
reply = Gtk.Label(label='Belum ada balasan')
box.pack_start(reply, False, False, 0)
draft.connect('changed', lambda field: (workspace / 'draft').write_text(field.get_text()))
button = Gtk.Button(label='Send to fixture')
def record_send(_):
    with (workspace / 'sent').open('a') as out:
        print(draft.get_text(), file=out)
button.connect('clicked', record_send)
def sent(_):
    window.set_title("Fixture inbox - delivered")
    reply.set_text('Anda: ' + draft.get_text())
    draft.set_text('')
button.connect('clicked', sent)
search = Gtk.Entry()
search.get_accessible().set_name('Search')
results = Gtk.Label()
search.connect('changed', lambda field: results.set_text('Match for ' + field.get_text()))
box.pack_start(draft, False, False, 0)
box.pack_start(button, False, False, 0)


window.add(box)
window.show_all()
Gtk.main()
"""


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        messages = request["messages"]
        assert "desktop.inspect" in messages[0]["content"]
        images = [part for m in messages if isinstance(m["content"],list) for part in m["content"] if part["type"]=="image_url"]
        for m in messages:
            if isinstance(m["content"],list):
                m["content"]=m["content"][0]["text"]
        results = [m["content"].split("\n", 1)[1] for m in messages
                   if m["content"].startswith("TOOL RESULT")]
        app = "TelegramDesktop"
        goal = next(m["content"] for m in reversed(messages)
                    if m["role"] == "user" and not m["content"].startswith("TOOL RESULT"))
        searching = goal == "Search Telegram for fixture phrase."
        target = dict(window="Fixture inbox")
        actions = [("desktop.scan",dict(target,vision=True)),("desktop.click",dict(target,x=102,y=122)),("desktop.input",dict(target,text="Bisa, Rina. Sampai besok jam 10!")),("desktop.key",dict(target,key="Tab")),("desktop.click",dict(target,x=184,y=160)),("desktop.scan",dict(target,expect="Sampai besok"))]
        assert len(images)==int(len(results)==1)
        if images:
            assert images[0]["image_url"]["url"].startswith("data:image/png;base64,iVBOR")
        if results:
            print(results[-1],flush=True)
        if len(results)==1:
            assert "Rina" in results[0], results
        if len(results)==6:
            assert "Bisa" in results[-1], results
        answer = actions[len(results)] if len(results)<len(actions) else None
        summary = "Match for fixture phrase" if searching else "Fixture message sent."
        result = ({"kind": "done", "summary": summary, "success": True} if answer is None
                  else {"kind": "tool", "name": answer[0], "arguments": answer[1]})
        history = [m["content"] for m in messages if m["role"]=="user"]
        if not any("Next milestone" in m for m in history):
            result = {"kind":"tool","name":"agent.plan","arguments":{"steps":[
                {"role":"communication","tool":"desktop.scan","target":"Fixture inbox","expect":"Sampai besok"}
            ]}}
        elif len(results)==5 and not any("Unverified milestone" in m for m in history):
            # Deliberate premature success must be rejected without another send.
            result = {"kind":"done","success":True,"summary":"premature"}
        if len(results)==6:
            assert any("All planned checks passed" in m for m in history)
        body = json.dumps({"choices": [{"message": {"content": json.dumps(result)}}]}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Model) as server, Desktop() as app:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = dict(app.env)
    env.pop("AT_SPI_BUS_ADDRESS", None)
    env["NO_AT_BRIDGE"] = "0"
    env["GDK_BACKEND"] = "x11"
    runtime = app.path / "runtime"
    runtime.mkdir(mode=0o700)
    env["XDG_RUNTIME_DIR"] = str(runtime)
    app.env = env
    launcher = subprocess.Popen(["/usr/libexec/at-spi-bus-launcher", "--launch-immediately"],
                                env=env, stderr=subprocess.DEVNULL)
    fixture = None
    try:
        def bus_ready():
            result = subprocess.run(
                ["gdbus", "call", "--session", "--dest", "org.a11y.Bus", "--object-path",
                 "/org/a11y/bus", "--method", "org.a11y.Bus.GetAddress"],
                env=env, capture_output=True, text=True, timeout=2)
            return result.returncode == 0

        wait_for(bus_ready)
        (app.path / 'chat.py').write_text(FIXTURE)
        db_path = app.path / "data/qyroq/qyroq.db"
        db_path.parent.mkdir(parents=True)
        launchers = app.path / "data/applications"
        launchers.mkdir()
        (launchers / "qyroq-launch-fixture.desktop").write_text(
            f"[Desktop Entry]\nType=Application\nName=Qyroq Launch Fixture\n"
            f"Exec=/usr/bin/python3 {app.path / 'chat.py'} {app.path}\n"
        )
        with sqlite3.connect(db_path) as db:
            db.execute("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
            db.executemany("INSERT INTO settings VALUES (?,?)", [
                ("workspace", str(app.path)), ("native:service", "custom"), ("native:custom:model", "fixture"),
                ("native:custom:endpoint", f"http://127.0.0.1:{server.server_port}/v1"),
            ])

        def sql(query, values=()):
            with sqlite3.connect(db_path) as db:
                return db.execute(query, values).fetchall()

        app.start(os.environ.get("QYROQ_BINARY", ROOT / "target/debug/qyroq"))
        time.sleep(.8)
        app.click(500, 747)
        app.type("buka Qyroq Launch Fixture")
        app.key("Return")
        wait_for(lambda: sql("SELECT state FROM actions WHERE tool='desktop.open'") == [("pending",)])
        time.sleep(.22)
        assert not (app.path / "launched").exists()
        def capture(name):
            from PIL import ImageGrab
            time.sleep(.4)
            directory = Path(os.environ.get("QYROQ_SMOKE_OUTPUT", app.path))
            directory.mkdir(exist_ok=True, parents=True)
            ImageGrab.grab(xdisplay=env['DISPLAY']).save(directory / (name + '.png'))
        def approve():
            app.xdo("windowraise",app.window)
            app.xdo("windowfocus",app.window)
            time.sleep(.3)
            app.approve_action()
        approve()
        wait_for(lambda: sql("SELECT state FROM runs") == [("completed",)])
        time.sleep(1)
        chat = app.xdo("search","--name","Fixture inbox").strip().splitlines()[-1]
        app.xdo('windowraise',chat)
        capture('inbox')
        app.xdo("windowfocus",app.window)
        app.click(500,747)
        app.type("Baca pesan terbaru dari Rina dan balas bahwa saya bisa.")
        app.key("Return")
        for index in range(3,9):
            wait_for(lambda: sql("SELECT state FROM actions WHERE id=?", (index,)) == [("pending",)])
            if index==7:
                app.xdo('windowraise',chat)
                capture('visual-draft')
            approve()
            wait_for(lambda: sql("SELECT state FROM actions WHERE id=?", (index,)) == [("completed",)])
        assert (app.path / "sent").read_text().splitlines() == ["Bisa, Rina. Sampai besok jam 10!"]
        wait_for(lambda: sql("SELECT state FROM runs ORDER BY id") == [("completed",)] * 2)
        app.xdo('windowraise',chat)
        assert sql("SELECT tool FROM actions WHERE tool LIKE 'agent.%'") == [('agent.plan',), ('agent.verify',)]
        capture('visual-sent')
        print(sql("SELECT tool,state FROM actions"))
    finally:
        print(sql("SELECT state,detail FROM runs"),sql("SELECT tool,state FROM actions"))

        for process in (fixture, launcher):
            if process is not None:
                process.terminate()
                process.wait(timeout=5)
        server.shutdown()
