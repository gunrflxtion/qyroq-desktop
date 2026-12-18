import os
import pathlib
import re
import shutil
import subprocess
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parents[1]
SDK = ROOT / ".cache/sdk/usr"


def tool(name):
    return shutil.which(name) or str(SDK / "bin" / name)


def wait_for(check, timeout=10):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = check()
        if value:
            return value
        time.sleep(0.04)
    raise AssertionError("Timed out waiting for the test condition")


class Desktop:
    def __enter__(self):
        self.temp = tempfile.TemporaryDirectory(prefix="qyroq-gui-")
        self.path = pathlib.Path(self.temp.name)
        read, write = os.pipe()
        self.xserver = subprocess.Popen([
            tool("Xvfb"), "-displayfd", str(write), "-screen", "0", "1280x900x24",
            "-nolisten", "tcp", "-ac",
        ], pass_fds=(write,), stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        os.close(write)
        with os.fdopen(read) as stream:
            display = stream.readline().strip()
        if not display:
            raise RuntimeError(self.xserver.stderr.read().decode())
        self.env = dict(os.environ, DISPLAY=f":{display}", WINIT_UNIX_BACKEND="x11",
                        XDG_DATA_HOME=str(self.path / "data"),
                        QYROQ_API_KEY="qyroq-local-test-key")
        self.env.pop("WAYLAND_DISPLAY", None)
        config = self.path / "dbus.conf"
        config.write_text('<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen>'
                          '<auth>EXTERNAL</auth><policy context="default"><allow user="*"/>'
                          '<allow own="*"/><allow send_destination="*"/>'
                          '<allow receive_sender="*"/></policy></busconfig>')
        bus = subprocess.check_output(["dbus-daemon", f"--config-file={config}", "--fork", "--print-address=1", "--print-pid=1"], text=True).splitlines()
        self.env["DBUS_SESSION_BUS_ADDRESS"] = bus[0]
        self.bus_pid = int(bus[1])
        self.process = None
        return self

    def start(self, binary=None):
        self.log = self.path / f"launch-{time.time_ns()}.log"
        with self.log.open("w") as output:
            self.process = subprocess.Popen([str(binary or ROOT / "target/release/qyroq")], env=self.env,
                                            stdout=output, stderr=output)
        try:
            wait_for(lambda: "qyroq-ready-us=" in self.log.read_text() or self.process.poll() is not None, timeout=30)
        except AssertionError as error:
            raise AssertionError(f"{error}\n{self.log.read_text()}") from error
        assert self.process.poll() is None, self.log.read_text()
        self.window = self.xdo("search", "--all", "--onlyvisible", "--pid", str(self.process.pid), "--name", "^Qyroq$").strip().splitlines()[-1]
        self.xdo("windowfocus", "--sync", self.window)
        return int(re.search(r"qyroq-ready-us=(\d+)", self.log.read_text())[1]) / 1000

    def xdo(self, *args):
        env = dict(self.env, LD_LIBRARY_PATH=str(SDK / "lib/x86_64-linux-gnu"))
        return subprocess.check_output([tool("xdotool"), *args], env=env, text=True, stderr=subprocess.PIPE)

    def click(self, x, y):
        self.xdo("mousemove", "--window", self.window, str(x), str(y), "click", "1")

    def type(self, text):
        self.xdo("type", "--clearmodifiers", "--delay", "1", text)

    def key(self, key):
        self.xdo("key", "--clearmodifiers", key)

    def approve_action(self, allow=True, always=False):
        from PIL import ImageGrab
        self.xdo("mousemove", "--window", self.window, "20", "40")
        geometry = self.xdo("getwindowgeometry", "--shell", self.window)
        values = dict(line.split("=", 1) for line in geometry.splitlines())
        x, y, width, height = [int(values[name]) for name in ["X", "Y", "WIDTH", "HEIGHT"]]

        def find_button():
            image = ImageGrab.grab(xdisplay=self.env["DISPLAY"]).convert("RGB")
            color = (37, 99, 235)
            for row in range(height - 181, 64, -3):
                for col in range(width - 325, 390, -4):
                    if all(image.getpixel((x + col - offset, y + row)) == color
                           for offset in (0, 8, 16, 24)):
                        return col + (100 if always else -10 if allow else -206), row
            return None

        self.click(*wait_for(find_button))

    def capture(self, destination):
        from PIL import ImageGrab
        time.sleep(0.15)
        geometry = self.xdo("getwindowgeometry", "--shell", self.window)
        values = dict(line.split("=", 1) for line in geometry.splitlines())
        x, y, width, height = [int(values[name]) for name in ["X", "Y", "WIDTH", "HEIGHT"]]
        ImageGrab.grab(xdisplay=self.env["DISPLAY"]).crop((x, y, x + width, y + height)).save(destination)

    def stop(self):
        if self.process and self.process.poll() is None:
            self.process.terminate()
            self.process.wait(timeout=5)

    def __exit__(self, *error):
        if error and error[0] and self.process and self.process.poll() is None:
            try:
                self.capture(ROOT / "output/native-gui-failure.png")
                (ROOT / "output/native-gui-failure.log").write_text(self.log.read_text())
            except Exception:
                pass
        self.stop()
        self.xserver.terminate()
        self.xserver.wait(timeout=5)
        os.kill(self.bus_pid, 15)
        self.temp.cleanup()
