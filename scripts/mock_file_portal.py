#!/usr/bin/env python3
import json
import pathlib
import subprocess
import sys


class FilePortal:
    def __init__(self, env, selected, log):
        self.env, self.selected, self.log = env, selected, log

    def __enter__(self):
        self.process = subprocess.Popen([sys.executable, __file__, str(self.selected), str(self.log)], env=self.env, stdout=subprocess.PIPE, text=True)
        assert self.process.stdout.readline().strip() == 'ready'
        return self

    def __exit__(self, *_):
        self.process.terminate()
        self.process.wait(timeout=5)


def serve(selected, log):
    import dbus
    import dbus.service
    from dbus.mainloop.glib import DBusGMainLoop
    from gi.repository import GLib
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    name = dbus.service.BusName('org.freedesktop.portal.Desktop', bus)

    class Request(dbus.service.Object):
        @dbus.service.signal('org.freedesktop.portal.Request', signature='ua{sv}')
        def Response(self, status, results):
            pass

    class Portal(dbus.service.Object):
        requests = []

        @dbus.service.method('org.freedesktop.portal.FileChooser', in_signature='ssa{sv}', out_signature='o', sender_keyword='sender')
        def OpenFile(self, parent, title, options, sender=None):
            path = f"/org/freedesktop/portal/desktop/request/{sender[1:].replace('.', '_')}/{options['handle_token']}"
            request = Request(bus, path)
            self.requests.append(request)
            log.write_text(json.dumps({'title': str(title), 'folder': bytes(options.get('current_folder', [])).rstrip(b'\0').decode()}))
            def respond():
                request.Response(dbus.UInt32(0), {'uris': dbus.Array([selected.as_uri()], signature='s')})
                return False
            GLib.timeout_add(100, respond)
            return dbus.ObjectPath(path)

    portal = Portal(bus, '/org/freedesktop/portal/desktop')
    print('ready', flush=True)
    GLib.MainLoop().run()


if __name__ == '__main__':
    serve(pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]))
