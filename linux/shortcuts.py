"""Desktop shortcuts. X11 grabs one chord. Wayland asks GlobalShortcuts."""
import ctypes as C
import ctypes.util
import uuid
from gi.repository import Gio, GLib

SERVICE = "org.freedesktop.portal.Desktop"
OBJECT = "/org/freedesktop/portal/desktop"
CAST = "org.freedesktop.portal.ScreenCast"
KEYS = "org.freedesktop.portal.GlobalShortcuts"
V = GLib.Variant


class XKeyEvent(C.Structure):
    _fields_ = [("kind", C.c_int), ("serial", C.c_ulong), ("synthetic", C.c_int),
                ("display", C.c_void_p), ("window", C.c_ulong), ("root", C.c_ulong),
                ("subwindow", C.c_ulong), ("time", C.c_ulong), ("x", C.c_int),
                ("y", C.c_int), ("x_root", C.c_int), ("y_root", C.c_int),
                ("state", C.c_uint), ("keycode", C.c_uint), ("screen", C.c_int)]


class XShortcut:
    def __init__(self, callback):
        self.callback = callback
        self.x = C.CDLL(C.util.find_library("X11") or "libX11.so.6")
        self.x.XOpenDisplay.restype = C.c_void_p
        self.x.XDefaultRootWindow.restype = C.c_ulong
        self.x.XSetErrorHandler.restype = C.c_void_p
        self.display = C.c_void_p(self.x.XOpenDisplay(None))
        if not self.display:
            raise RuntimeError("Cannot open the X11 display.")
        root = C.c_ulong(self.x.XDefaultRootWindow(self.display))
        self.code = self.x.XKeysymToKeycode(self.display, ord("r"))
        self.down = False
        self.watch = None
        if not self.code:
            self.close()
            raise RuntimeError("No R key in this layout.")
        self.x.XkbSetDetectableAutoRepeat(self.display, 1, None)
        errors = []

        @C.CFUNCTYPE(C.c_int, C.c_void_p, C.c_void_p)
        def trap(display, error):
            errors.append(True)
            return 0

        previous = self.x.XSetErrorHandler(trap)
        try:
            # ShiftMask | ControlMask, with and without Caps Lock and Num Lock.
            for locks in (0, 2, 16, 18):
                self.x.XGrabKey(self.display, self.code, 5 | locks, root, 0, 1, 1)
            self.x.XSync(self.display, 0)
        finally:
            self.x.XSetErrorHandler(C.c_void_p(previous))
        if errors:
            self.close()
            raise RuntimeError("Shortcut already in use.")
        self.watch = GLib.io_add_watch(self.x.XConnectionNumber(self.display),
                                       GLib.PRIORITY_DEFAULT, GLib.IO_IN, self.events)

    def events(self, *_):
        event = (C.c_long * 24)()
        while self.display and self.x.XPending(self.display):
            self.x.XNextEvent(self.display, C.byref(event))
            key = XKeyEvent.from_buffer(event)
            if key.keycode == self.code and key.kind in (2, 3) and self.down != (key.kind == 2):
                self.down = key.kind == 2
                self.callback(self.down)
        return bool(self.display)

    def close(self):
        if self.watch:
            GLib.source_remove(self.watch)
            self.watch = None
        if self.display:
            self.x.XCloseDisplay(self.display)
            self.display = None


def token():
    return "rr" + uuid.uuid4().hex


def close_portal(bus, path, interface):
    bus.call(SERVICE, path, interface, "Close", None, None, Gio.DBusCallFlags.NONE,
             5000, None, None)


class Portal:
    """Track asynchronous requests independently for shortcuts and screen capture."""
    def __init__(self, bus, interface, failed):
        self.bus = bus
        self.interface = interface
        self.failed = failed
        self.session = self.pending = self.listener = None
        self.signals = []
        self.generation = 0

    def request(self, method, signature, args, options, continuation):
        handle = token()
        sender = self.bus.get_unique_name()[1:].replace(".", "_")
        self.pending = OBJECT + "/request/" + sender + "/" + handle
        options["handle_token"] = V("s", handle)
        generation = self.generation

        def response(connection, sender, path, interface, signal, params):
            if generation != self.generation or path != self.pending:
                return
            self.bus.signal_unsubscribe(self.listener)
            self.listener = self.pending = None
            try:
                code, values = params.unpack()
                if code:
                    self.failed("Selection canceled." if code == 1 else "The portal denied the request.")
                    return
                continuation(values)
            except Exception as error:
                self.failed(str(error))

        self.listener = self.bus.signal_subscribe(
            SERVICE, "org.freedesktop.portal.Request", "Response", self.pending, None,
            Gio.DBusSignalFlags.NONE, response)
        self.bus.call_sync(SERVICE, OBJECT, self.interface, method, V(signature, (*args, options)),
                           None, Gio.DBusCallFlags.NONE, 5000, None)

    def create(self, callback, closed):
        def created(result):
            self.session = result["session_handle"]
            generation = self.generation

            def ended(*_):
                if generation == self.generation:
                    self.session = None
                    closed()

            self.signals.append(self.bus.signal_subscribe(
                SERVICE, "org.freedesktop.portal.Session", "Closed", self.session, None,
                Gio.DBusSignalFlags.NONE, ended))
            callback()

        self.request("CreateSession", "(a{sv})", (),
                     {"session_handle_token": V("s", token())}, created)

    def close(self):
        self.generation += 1
        for signal in self.signals:
            self.bus.signal_unsubscribe(signal)
        self.signals.clear()
        if self.listener:
            self.bus.signal_unsubscribe(self.listener)
            self.listener = None
        if self.pending:
            close_portal(self.bus, self.pending, "org.freedesktop.portal.Request")
            self.pending = None
        if self.session:
            close_portal(self.bus, self.session, "org.freedesktop.portal.Session")
            self.session = None

    def shortcuts(self, callback, success):
        def changed(connection, sender, path, interface, signal, params):
            session, name, *_ = params.unpack()
            if session == self.session and name == "record":
                callback(signal == "Activated")

        def bound(result):
            shortcuts = result.get("shortcuts", [])
            for name, info in shortcuts:
                if name == "record" and info.get("trigger_description"):
                    success(info["trigger_description"])
                    return
            self.failed("No shortcut assigned.")

        def bind():
            for event in ("Activated", "Deactivated"):
                self.signals.append(self.bus.signal_subscribe(
                    SERVICE, KEYS, event, OBJECT, None, Gio.DBusSignalFlags.NONE, changed))
            definition = [("record", {"description": V("s", "Start or stop RustReel"),
                                      "preferred_trigger": V("s", "CTRL+SHIFT+r")})]
            self.request("BindShortcuts", "(oa(sa{sv})sa{sv})", (self.session, definition, ""), {}, bound)

        self.create(bind, lambda: self.failed("Shortcut session closed."))
