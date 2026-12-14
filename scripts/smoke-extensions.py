#!/usr/bin/env python3
import json
import sqlite3
import subprocess
import time

from gui_harness import Desktop, ROOT, wait_for


with Desktop() as app:
    workspace = app.path / "workspace"
    workspace.mkdir()
    subprocess.run(["git", "init", "-q", str(workspace)], check=True)
    (workspace / "staged.txt").write_text("Qyroq staged fixture\n")
    subprocess.run(["git", "-C", str(workspace), "add", "staged.txt"], check=True)
    database = app.path / "data/qyroq/qyroq.db"
    database.parent.mkdir(parents=True)
    with sqlite3.connect(database) as db:
        db.execute("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
        db.execute("INSERT INTO settings VALUES ('workspace',?)", (str(workspace),))

    def setting(key):
        with sqlite3.connect(database) as db:
            return db.execute("SELECT value FROM settings WHERE key=?", (key,)).fetchone()

    app.start()
    time.sleep(.35)
    app.click(1130, 152)
    time.sleep(.2)
    app.click(390, 156)
    app.capture(ROOT / "output/v0317-review.png")
    app.click(75, 771)
    time.sleep(.2)
    app.click(78, 389)
    time.sleep(.2)
    app.click(305, 221)
    app.key("ctrl+a")
    plugin = {"name": "fixture", "argv": ["python3", "./fixture.py"], "enabled": False}
    app.type(json.dumps([plugin]))
    app.click(302, 450)
    wait_for(lambda: setting("plugins:local"))
    assert json.loads(setting("plugins:local")[0]) == [plugin]
    app.click(78, 431)
    time.sleep(.2)
    app.click(312, 197)
    app.type("example/qyroq-sync")
    app.click(300, 279)
    wait_for(lambda: setting("sync:repo") == ("example/qyroq-sync",))
    app.capture(ROOT / "output/v0317-cloud.png")
    print("PASS GUI: Git Review, local plugin registry, and Cloud Sync repository settings")
