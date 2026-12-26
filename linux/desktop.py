"""Private GTK 3 / PipeWire adapter embedded in the Linux executable."""
import os
import shutil
import subprocess
import sys
import time
import uuid
from pathlib import Path
import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Gst", "1.0")
from gi.repository import Gtk, Gdk, Gio, GLib, Gst

V = GLib.Variant
SERVICE = "org.freedesktop.portal.Desktop"
OBJECT = "/org/freedesktop/portal/desktop"
CAST = "org.freedesktop.portal.ScreenCast"
ROOT = Path(sys.argv[1])


def rust(command):
    print(command, flush=True)
    reply = sys.stdin.readline().rstrip("\n")
    if not reply.startswith("OK "):
        raise RuntimeError(reply[4:] or "Recorder did not respond")
    return reply[3:]


class Desktop:
    def __init__(self):
        self.window = Gtk.Window(title="RustReel")
        self.window.set_default_size(374, 272)
        self.window.set_resizable(False)
        self.window.connect("delete-event", self.close)
        self.window.connect("key-press-event", self.key)
        self.box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
        self.box.set_border_width(24)
        self.window.add(self.box)
        title = Gtk.Label()
        title.set_markup('<span size="xx-large" weight="bold">RustReel</span>')
        self.box.add(title)
        self.status = Gtk.Label(label="MP4   ·   Video only")
        self.status.set_line_wrap(True)
        self.status.set_max_width_chars(40)
        self.box.add(self.status)
        self.button = Gtk.Button(label="Choose a display or window")
        self.button.get_style_context().add_class("record")
        self.button.connect("clicked", self.toggle)
        self.box.add(self.button)
        folder = Gtk.Button(label="Open recordings")
        folder.connect("clicked", self.folder)
        self.box.add(folder)
        self.box.add(Gtk.Label(label="Ctrl + Shift + R    ·    when this window is active"))
        css = Gtk.CssProvider()
        css.load_from_data(b'window {background:#171719;color:#fafafa;} button {padding:9px;border-radius:10px;} button.record {background:#ff743b;color:#171719;text-shadow:none;font-weight:bold;}')
        Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        self.session = self.pipeline = self.fd = self.listener = None
        self.timer = self.finalizer = self.closed_listener = None
        self.state = "idle"
        self.quitting = False
        self.generation = 0
        self.window.show_all()

    def folder(self, *_):
        try:
            ROOT.mkdir(exist_ok=True)
            Gio.AppInfo.launch_default_for_uri(ROOT.as_uri(), None)
        except Exception as e:
            self.status.set_text(str(e))

    def key(self, _, event):
        mask = Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.SHIFT_MASK
        if event.state & mask == mask and event.keyval in (Gdk.KEY_R, Gdk.KEY_r):
            self.toggle()
            return True
        return False

    def close(self, *_):
        self.quitting = True
        if self.state == "active":
            self.toggle()
        elif self.state != "saving":
            self.reset()
        return True

    def request(self, method, signature, args, options, continuation):
        # Subscribe to the deterministic request path before making the call.
        token = "rr" + uuid.uuid4().hex
        sender = self.bus.get_unique_name()[1:].replace(".", "_")
        expected = OBJECT + "/request/" + sender + "/" + token
        options["handle_token"] = V("s", token)
        generation = self.generation

        def response(connection, sender, path, interface, signal, params):
            if generation != self.generation:
                return
            self.bus.signal_unsubscribe(self.listener)
            self.listener = None
            try:
                code, values = params.unpack()
                if code:
                    self.reset("Selection canceled." if code == 1 else "The portal denied the request.")
                    return
                continuation(values)
            except Exception as e:
                self.reset(str(e))

        self.listener = self.bus.signal_subscribe(
            SERVICE, "org.freedesktop.portal.Request", "Response", expected,
            None, Gio.DBusSignalFlags.NONE, response)
        self.bus.call_sync(SERVICE, OBJECT, CAST, method,
                           V(signature, (*args, options)), None,
                           Gio.DBusCallFlags.NONE, 10000, None)

    def created(self, result):
        self.session = result["session_handle"]
        generation = self.generation
        def closed(*_):
            if self.generation != generation:
                return
            if self.state == "active":
                self.toggle()
            elif self.state == "selecting":
                self.reset("Session ended.")
        self.closed_listener = self.bus.signal_subscribe(
            SERVICE, "org.freedesktop.portal.Session", "Closed", self.session, None,
            Gio.DBusSignalFlags.NONE, closed)
        props = lambda name: self.bus.call_sync(
            SERVICE, OBJECT, "org.freedesktop.DBus.Properties", "Get",
            V("(ss)", (CAST, name)), None, Gio.DBusCallFlags.NONE, 5000, None).unpack()[0]
        sources = props("AvailableSourceTypes") & 3
        if not sources:
            raise RuntimeError("The portal offers no windows or displays.")
        options = {"types": V("u", sources), "multiple": V("b", False)}
        try:
            if props("AvailableCursorModes") & 2:
                options["cursor_mode"] = V("u", 2)
        except GLib.Error:
            pass
        self.request("SelectSources", "(oa{sv})", (self.session,), options, self.selected)

    def selected(self, result):
        self.request("Start", "(osa{sv})", (self.session, ""), {}, self.capture)

    def capture(self, result):
        node, metadata = result["streams"][0]
        handle, fds = self.bus.call_with_unix_fd_list_sync(
            SERVICE, OBJECT, CAST, "OpenPipeWireRemote", V("(oa{sv})", (self.session, {})),
            None, Gio.DBusCallFlags.NONE, 10000, None, None)
        self.fd = fds.get(handle.unpack()[0])
        destination = rust("BEGIN " + time.strftime("%Y-%m-%d_%H-%M-%S"))
        # Preserve aspect ratio. A two-pixel alignment prevents odd 4:2:0 frames.
        w, h = metadata.get("size", (0, 0))
        geometry = ""
        if w > 1 and h > 1:
            ratio = min(1.0, 1920 / max(w, h))
            geometry = ",width=%d,height=%d" % (max(2, int(w*ratio)&~1), max(2, int(h*ratio)&~1))
        self.pipeline = Gst.parse_launch(
            "pipewiresrc name=source do-timestamp=true ! queue max-size-buffers=5 leaky=downstream ! "
            "videoconvert ! videoscale ! videorate ! video/x-raw,format=I420,framerate=30/1" + geometry +
            " ! x264enc speed-preset=veryfast tune=zerolatency bitrate=4500 key-int-max=60 ! "
            "h264parse ! mp4mux ! filesink name=destination")
        source = self.pipeline.get_by_name("source")
        source.set_property("fd", self.fd)
        source.set_property("path", str(node))
        self.pipeline.get_by_name("destination").set_property("location", destination)
        bus = self.pipeline.get_bus()
        bus.add_signal_watch()
        bus.connect("message", self.on_message)
        if self.pipeline.set_state(Gst.State.PLAYING) == Gst.StateChangeReturn.FAILURE:
            raise RuntimeError("Could not start GStreamer.")
        rust("START")
        self.state = "active"
        self.button.set_sensitive(True)
        self.button.set_label("Stop")
        self.since = time.monotonic()
        self.timer = GLib.timeout_add(500, self.tick)
        self.tick()
        self.window.iconify()

    def tick(self):
        elapsed = int(time.monotonic() - self.since)
        text = "Recording   %02d:%02d" % divmod(elapsed, 60)
        self.status.set_text(text)
        self.window.set_title("RustReel  ·  " + text)
        return True

    def toggle(self, *_):
        try:
            if self.state == "active":
                self.state = "saving"
                self.button.set_sensitive(False)
                self.button.set_label("Saving…")
                rust("STOP")
                if not self.pipeline.send_event(Gst.Event.new_eos()):
                    raise RuntimeError("Could not close the stream.")
                self.finalizer = GLib.timeout_add_seconds(15, self.on_timeout)
            elif self.state == "idle":
                self.state = "selecting"
                self.button.set_sensitive(False)
                self.status.set_text("Select a source in the system picker.")
                self.request("CreateSession", "(a{sv})", (),
                             {"session_handle_token": V("s", "rr"+uuid.uuid4().hex)}, self.created)
        except Exception as e:
            self.reset(str(e))

    def on_timeout(self):
        self.finalizer = None
        self.reset("Save incomplete. Check Recordings.")
        return False

    def on_message(self, bus, message):
        if self.pipeline is None or bus != self.pipeline.get_bus():
            return
        if message.type == Gst.MessageType.ERROR:
            self.reset(str(message.parse_error()[0]))
        elif message.type == Gst.MessageType.EOS:
            try:
                if self.state == "active":
                    rust("STOP")
                self.pipeline.set_state(Gst.State.NULL)
                clip = Path(rust("FINISH"))
                copied = False
                cmd = None
                if os.environ.get("WAYLAND_DISPLAY") and shutil.which("wl-copy"):
                    cmd = ["wl-copy", "--type", "text/uri-list"]
                elif os.environ.get("DISPLAY") and shutil.which("xclip"):
                    cmd = ["xclip", "-selection", "clipboard", "-t", "text/uri-list"]
                if cmd:
                    try:
                        copied = subprocess.run(cmd, input=(clip.as_uri()+"\r\n").encode(),
                                                 stdout=subprocess.DEVNULL, timeout=3).returncode == 0
                    except (OSError, subprocess.TimeoutExpired):
                        pass
                self.reset("MP4 saved and copied." if copied else "MP4 saved in Recordings.")
            except Exception as e:
                self.reset(str(e))

    def reset(self, text=""):
        self.generation += 1
        self.state = "idle"
        for timer in (self.timer, self.finalizer):
            if timer:
                GLib.source_remove(timer)
        self.timer = self.finalizer = None
        for listener in (self.listener, self.closed_listener):
            if listener:
                self.bus.signal_unsubscribe(listener)
        self.listener = self.closed_listener = None
        if self.pipeline:
            self.pipeline.get_bus().remove_signal_watch()
            self.pipeline.set_state(Gst.State.NULL)
            self.pipeline = None
        if self.fd is not None:
            try:
                os.close(self.fd)
            except OSError:
                pass
            self.fd = None
        if self.session:
            self.bus.call(SERVICE, self.session, "org.freedesktop.portal.Session", "Close",
                          None, None, Gio.DBusCallFlags.NONE, 5000, None, None)
            self.session = None
        rust("ABORT")
        if self.quitting:
            Gtk.main_quit()
            return
        self.button.set_sensitive(True)
        self.status.set_text(text)
        self.button.set_label("Choose a display or window")
        self.window.set_title("RustReel")
        self.window.present()


if __name__ == "__main__":
    Gst.init(None)
    desktop = Desktop()
    Gtk.main()
