#!/usr/bin/env python3
import hashlib
import os
from pathlib import Path
import sqlite3
import subprocess
import time

from gui_harness import Desktop, ROOT, wait_for


def systemctl(*args):
    return subprocess.run(["systemctl", "--user", *args], capture_output=True, text=True)


def open_automation(app):
    time.sleep(.4)
    app.click(75, 770)
    time.sleep(.15)
    app.click(85, 342)
    time.sleep(.25)


with Desktop() as app:
    app.env["DBUS_SESSION_BUS_ADDRESS"] = os.environ.get(
        "DBUS_SESSION_BUS_ADDRESS", f"unix:path={os.environ['XDG_RUNTIME_DIR']}/bus"
    )
    assert systemctl("show", "--property=Version").returncode == 0, "systemd user session required"
    workspace = app.path / "workspace"
    workspace.mkdir()
    (workspace / "note.txt").write_text("workflow fixture\n")
    database = app.path / "data/qyroq/qyroq.db"
    database.parent.mkdir(parents=True)
    with sqlite3.connect(database) as db:
        db.execute("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
        db.execute("INSERT INTO settings VALUES ('workspace',?)", (str(workspace),))

    def sql(query):
        with sqlite3.connect(database) as db:
            return db.execute(query).fetchall()

    timer_base = f"qyroq-{hashlib.sha256(os.fsencode(database.resolve())).hexdigest()[:12]}-workflow-1"
    timer = f"{timer_base}.timer"
    service = f"{timer_base}.service"
    config = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "systemd/user"
    data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share") / "systemd/timers"
    try:
        app.start()
        open_automation(app)
        app.capture(ROOT / "output/v0315-automation.png")
        app.click(540, 193)
        app.type("Workspace listing")
        app.click(900, 239)
        app.capture(ROOT / "output/v0315-automation-draft.png")
        app.click(502, 312)
        wait_for(lambda: sql("SELECT name FROM workflows") == [("Workspace listing",)])
        app.capture(ROOT / "output/v0315-automation-saved.png")
        app.click(477, 411)
        wait_for(lambda: sql("SELECT state FROM runs") == [("completed",)])
        assert "note.txt" in sql("SELECT output FROM actions")[0][0]
        app.click(580, 376)
        app.type("*-*-* *:*:00/5")
        app.click(912, 376)
        wait_for(lambda: sql("SELECT enabled FROM schedules") == [(1,)])
        wait_for(lambda: systemctl("is-active", timer).returncode == 0)
        app.stop()
        latest = sql("SELECT max(id) FROM runs")[0][0]
        wait_for(lambda: sql(f"SELECT count(*) FROM runs WHERE id>{latest} AND state='completed'")[0][0] > 0, timeout=15)
        assert sql("SELECT count(DISTINCT session_id) FROM runs") == [(1,)]
        app.start()
        open_automation(app)
        app.click(330, 201)
        app.capture(ROOT / "output/v0315-automation-enabled.png")
        app.click(912, 303)
        wait_for(lambda: sql("SELECT enabled FROM schedules") == [(0,)])
        wait_for(lambda: systemctl("is-active", timer).returncode != 0)
        systemctl("stop", service)
        count = sql("SELECT count(*) FROM runs")
        result = subprocess.run(
            [ROOT / "target/release/qyroq", "--run-scheduled-workflow", "1"],
            env=app.env, capture_output=True, text=True, check=True,
        )
        assert "Schedule disabled." in result.stdout
        assert sql("SELECT count(*) FROM runs") == count
        print("PASS Automation GUI: save, run, scheduled execution with GUI closed, disable")
    finally:
        for unit in (timer, service):
            systemctl("stop", unit)
        systemctl("disable", timer)
        for path in (config / timer, config / service, data / f"stamp-{timer}"):
            path.unlink(missing_ok=True)
        systemctl("daemon-reload")
