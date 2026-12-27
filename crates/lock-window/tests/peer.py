"""Drive KDE's unmodified worker on a private peer connection. See compare.rs."""
import json, subprocess, sys
from gi.repository import Gio, GLib

events = []
loop = GLib.MainLoop()
answers = iter(json.load(sys.stdin))
methods = dict(Ping="s", MaskedPrompt="ss", Prompt="ss", ErrorMessage="s", InfoMessage="s", StartFailedDelay="u")
xml = "".join(f'<method name="{name}"><arg type="{args[0]}" direction="in"/>'
              + ('<arg type="s" direction="out"/>' if len(args) > 1 else "") + "</method>" for name, args in methods.items())
interface = "org.kde.plasma.screenlocker"
node = Gio.DBusNodeInfo.new_for_xml(f'<node><interface name="{interface}">{xml}</interface></node>')
path = "/org/kde/plasma/screenlocker"

def done(bus, result):
    # The XML comment has failure and success backwards. The enum and both programs agree.
    try:
        code, = bus.call_finish(result).unpack()
        events.append(["no", "yes", "absent"][code])
    except GLib.Error:
        events.append("died")
    loop.quit()

def handle(bus, sender, where, iface, method, args, reply):
    if method == "Ping":
        reply.return_value(None)
        bus.call(None, path + "/worker", interface + ".worker", "Authenticate", None,
                 GLib.VariantType("(i)"), Gio.DBusCallFlags.NONE, 25000, None, done)
        return
    value, = args.unpack()
    if method == "StartFailedDelay":
        events.append("delay" if value else "delay of nothing")
    else:
        events.append(dict(Prompt="q", MaskedPrompt="s", ErrorMessage="e", InfoMessage="i")[method] + value)
    reply.return_value(GLib.Variant("(s)", (next(answers),)) if method.endswith("Prompt") else None)

def connected(server, bus):
    global connection
    connection = bus
    bus.register_object(path, node.interfaces[0], handle, None, None)
    return True

server = Gio.DBusServer.new_sync("unix:tmpdir=/tmp", Gio.DBusServerFlags.AUTHENTICATION_REQUIRE_SAME_USER,
                                Gio.dbus_generate_guid(), None, None)
server.connect("new-connection", connected)
server.start()
worker = subprocess.Popen(["/usr/lib/kscreenlocker_worker", *sys.argv[1:]], stdin=subprocess.PIPE, stdout=sys.stderr)
try:
    worker.stdin.write(server.get_client_address().encode())
    worker.stdin.close()
    GLib.timeout_add_seconds(30, loop.quit)
    loop.run()
    print(json.dumps(events))
finally:
    worker.kill()
    worker.wait()
