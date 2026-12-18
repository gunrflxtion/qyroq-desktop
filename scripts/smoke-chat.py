"""Check a restored file report without contacting a provider."""
import argparse
import sqlite3
import subprocess
import time

from gui_harness import Desktop, ROOT

REPORT = r"""Ada **4 file** baru di dua folder.

**Downloads:**
- window.zip (23,8 MB)
- catatan.txt

**Pictures\Screenshots:**
- Screenshot 09.05.png
- Screenshot 10.15.png

Salinan di `Compressed` belum dihapus."""


def seed(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    with sqlite3.connect(path) as db:
        db.executescript("""
            CREATE TABLE sessions(id INTEGER PRIMARY KEY, title TEXT NOT NULL,
                created_at INTEGER NOT NULL DEFAULT(unixepoch()));
            CREATE TABLE messages(id INTEGER PRIMARY KEY, session_id INTEGER NOT NULL,
                role TEXT NOT NULL, content TEXT NOT NULL);
            INSERT INTO sessions(title) VALUES ('Agent 1');
            INSERT INTO messages(session_id,role,content)
                VALUES (1,'user','File apa saja yang baru hari ini?');
        """)
        db.execute("INSERT INTO messages(session_id,role,content) VALUES(1,'assistant',?)", (REPORT,))


def verify(path):
    image = subprocess.check_output(["convert", str(path), "-resize", "200%", "-negate", "png:-"])
    result = subprocess.check_output(["tesseract", "stdin", "stdout", "--psm", "11"], input=image).decode()
    for expected in ("Downloads", "window.zip", "Screenshot"):
        assert expected.lower().replace(" ", "") in result.lower().replace(" ", ""), result
    assert "Select text" not in result and "**" not in result, result


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary")
    args = parser.parse_args()
    output = ROOT / "output/chat-report.png"
    output.parent.mkdir(exist_ok=True)
    with Desktop() as desktop:
        seed(desktop.path / "data/qyroq/qyroq.db")
        desktop.start(args.binary)
        time.sleep(1)
        desktop.capture(output)
        verify(output)
        # Drag over the filename in the formatted reply, without a mode switch.
        desktop.xdo("mousemove", "--window", desktop.window, "272", "264",
                    "mousedown", "1", "sleep", "0.1", "mousemove", "--window",
                    desktop.window, "345", "264", "sleep", "0.2", "mouseup", "1")
        desktop.key("ctrl+c")
        time.sleep(.25)
        copied = subprocess.check_output(["xclip", "-selection", "clipboard", "-o"],
                                         env=desktop.env, timeout=3, text=True)
        assert copied == "window.zip", repr(copied)
        print("PASS formatted report and direct selection")
