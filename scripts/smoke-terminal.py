#!/usr/bin/env python3
import os
from pathlib import Path
import sqlite3
import subprocess
import time

from gui_harness import Desktop, ROOT, wait_for


with Desktop() as app:
    workspace = app.path / "workspace"
    workspace.mkdir()
    (workspace / "sub").mkdir()
    app.env.update(SHELL="/bin/bash", HISTFILE=os.devnull)
    database = app.path / "data/qyroq/qyroq.db"
    database.parent.mkdir(parents=True)
    with sqlite3.connect(database) as db:
        db.execute("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
        db.execute("INSERT INTO settings VALUES ('workspace',?)", (str(workspace),))

    def run(command):
        app.type(command)
        app.key("Return")

    def resize(width, height):
        app.xdo("windowsize", "--sync", app.window, str(width), str(height))
        time.sleep(.35)

    app.start()
    app.click(1130, 221)
    time.sleep(.35)
    app.click(300, 235)
    run('test -t 0 && test -t 1 && printf "%s" "$$" > pid && stty size > initial')
    wait_for(lambda: (workspace / "initial").is_file() and (workspace / "initial").stat().st_size > 0)
    rows, cols = map(int, (workspace / "initial").read_text().split())
    assert rows > 25 and cols > 80, (rows, cols)

    app.type("draft")
    app.xdo("key", "--repeat", "5", "BackSpace")
    app.type("printf fixed > corrected")
    app.key("Return")
    wait_for(lambda: (workspace / "corrected").is_file())
    assert (workspace / "corrected").read_text() == "fixed"

    run("sleep 90")
    time.sleep(.3)
    app.key("ctrl+c")
    run("printf interrupted > signal")
    wait_for(lambda: (workspace / "signal").is_file(), timeout=3)

    resize(1120, 690)
    run("stty size > resized")
    wait_for(lambda: (workspace / "resized").is_file() and (workspace / "resized").stat().st_size > 0)
    new_rows, new_cols = map(int, (workspace / "resized").read_text().split())
    assert new_rows < rows and new_cols < cols, ((rows, cols), (new_rows, new_cols))
    resize(1280, 840)

    run("cd sub")
    app.click(1130, 153)
    time.sleep(.2)
    app.click(1130, 221)
    time.sleep(.2)
    run('printf "%s" "$$" > resumed')
    wait_for(lambda: (workspace / "sub/resumed").is_file())
    assert (workspace / "sub/resumed").read_text() == (workspace / "pid").read_text()

    run("vi -u NONE -i NONE -n edit.txt")
    time.sleep(.5)
    app.key("i")
    app.type("interactive vi works")
    app.capture(ROOT / "output/v0316-vi.png")
    app.key("Escape")
    app.type(":wq")
    app.key("Return")
    wait_for(lambda: (workspace / "sub/edit.txt").is_file())
    assert (workspace / "sub/edit.txt").read_text() == "interactive vi works\n"

    run("top -d 1")
    time.sleep(.75)
    app.capture(ROOT / "output/v0316-top.png")
    app.key("q")
    time.sleep(.2)

    subprocess.run(
        ["xclip", "-selection", "clipboard"], env=app.env,
        input=b"printf pasted > clipboard", check=True, stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    app.xdo("mousemove", "--window", app.window, "400", "250", "click", "3")
    app.capture(ROOT / "output/v0316-terminal-menu.png")
    app.click(436, 286)
    time.sleep(.2)
    app.key("Return")
    wait_for(lambda: (workspace / "sub/clipboard").is_file())
    assert (workspace / "sub/clipboard").read_text() == "pasted"

    pid = int((workspace / "pid").read_text())
    run("exit")
    wait_for(lambda: not Path(f"/proc/{pid}").exists())
    print("PASS PTY GUI: typing, Backspace, Ctrl+C, resize, persistent shell, vi, top and context paste")
