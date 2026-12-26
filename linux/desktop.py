"""Source chooser for an X11 desktop or a portal-approved stream."""
import sys
import threading
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gtk, Gdk, GdkPixbuf

ROOT = Path(sys.argv[1])


def rust(command):
    print(command, flush=True)
    reply = sys.stdin.readline().rstrip("\n")
    if not reply.startswith("OK "):
        raise RuntimeError(reply[4:] or "Recorder did not respond")
    return reply[3:]


def clip_rect(a, b, bounds, original):
    def point(p):
        return [min(n, max(0, round(v * n / limit))) for v, n, limit in zip(p, original, bounds)]
    (x, y), (x2, y2) = point(a), point(b)
    return min(x, x2), min(y, y2), abs(x2-x), abs(y2-y)


class RegionPicker:
    """Drag on the actual source frame. Never sample outside a portal grant."""
    def __init__(self, sample, original, callback):
        self.original = original
        self.callback = callback
        self.dialog = Gtk.Window(title="Select region  ·  Drag to record  ·  Esc to cancel")
        self.dialog.set_position(Gtk.WindowPosition.CENTER)
        self.dialog.set_keep_above(True)
        self.dialog.set_resizable(False)
        monitor = Gdk.Display.get_default().get_monitor(0).get_workarea()
        w, h = original
        ratio = min(1, (monitor.width-90)/w, (monitor.height-120)/h)
        self.bounds = (max(1, int(w*ratio)), max(1, int(h*ratio)))
        buffer = sample.get_buffer()
        pixels = GLib.Bytes.new(buffer.extract_dup(0, buffer.get_size()))
        pixbuf = GdkPixbuf.Pixbuf.new_from_bytes(
            pixels, GdkPixbuf.Colorspace.RGB, False, 8, w, h, (3*w+3) & ~3)
        self.image = pixbuf.scale_simple(*self.bounds, GdkPixbuf.InterpType.BILINEAR)
        self.area = Gtk.DrawingArea()
        self.area.set_size_request(*self.bounds)
        self.area.add_events(Gdk.EventMask.BUTTON_PRESS_MASK | Gdk.EventMask.BUTTON_RELEASE_MASK |
                             Gdk.EventMask.BUTTON1_MOTION_MASK)
        self.area.connect("draw", self.draw)
        self.area.connect("button-press-event", self.press)
        self.area.connect("motion-notify-event", self.move)
        self.area.connect("button-release-event", self.release)
        self.dialog.connect("key-press-event", self.key)
        self.dialog.connect("delete-event", lambda *_: self.callback(None))
        self.start = self.end = None
        self.dialog.add(self.area)
        self.dialog.show_all()
        self.area.get_window().set_cursor(Gdk.Cursor.new_for_display(
            Gdk.Display.get_default(), Gdk.CursorType.CROSSHAIR))
        self.dialog.present()

    def key(self, _, event):
        if event.keyval == Gdk.KEY_Escape:
            self.callback(None)
            return True
        return False

    def press(self, _, event):
        if event.button == 1:
            self.start = self.end = (event.x, event.y)
            self.area.queue_draw()

    def move(self, _, event):
        if self.start:
            self.end = (event.x, event.y)
            self.area.queue_draw()

    def release(self, _, event):
        if self.start and event.button == 1:
            rect = clip_rect(self.start, (event.x, event.y), self.bounds, self.original)
            if min(rect[2:]) >= 16:
                self.callback(rect)
            else:
                self.start = None
                self.area.queue_draw()

    def draw(self, _, context):
        Gdk.cairo_set_source_pixbuf(context, self.image, 0, 0)
        context.paint()
        context.set_source_rgba(0, 0, 0, .45)
        context.paint()
        if self.start:
            x, y, w, h = clip_rect(self.start, self.end, self.bounds, self.bounds)
            rect = clip_rect(self.start, self.end, self.bounds, self.original)
            Gdk.cairo_set_source_pixbuf(context, self.image, 0, 0)
            context.rectangle(x, y, w, h)
            context.fill_preserve()
            context.set_source_rgb(1, .41, .18)
            context.set_line_width(2)
            context.stroke()
            context.move_to(x+6, max(18, y-8))
            context.set_font_size(15)
            context.show_text(f"{rect[2]} × {rect[3]} px")
        return False


def x11_sources(window, mode):
    from gi.repository import GdkX11
    display = Gdk.Display.get_default()
    output = []
    if mode != 1:
        for i in range(display.get_n_monitors()):
            monitor = display.get_monitor(i)
            area = monitor.get_geometry()
            s = monitor.get_scale_factor()
            x, y = area.x*s, area.y*s
            w, h = area.width*s, area.height*s
            output.append((f"{monitor.get_model() or 'Display'} {i+1}   ·   {w} × {h}",
                           {"startx": x, "starty": y, "endx": x+w-1, "endy": y+h-1}, None))
        return output

    # Ask the X11 window manager for its client list, filtering out our own controls.
    for client in reversed(Gdk.Screen.get_default().get_window_stack() or []):
        if client == window.get_window() or client.is_destroyed():
            continue
        if client.get_state() & (Gdk.WindowState.ICONIFIED | Gdk.WindowState.WITHDRAWN):
            continue
        xid = GdkX11.X11Window.get_xid(client)
        name = None
        for atom in ("_NET_WM_NAME", "WM_NAME"):
            try:
                prop = Gdk.property_get(client, Gdk.Atom.intern(atom, False),
                                        Gdk.Atom.intern("UTF8_STRING" if atom.startswith("_") else "STRING", False),
                                        0, 512, False)
                if prop:
                    name = bytes(prop[-1]).decode("utf-8", "replace").strip("\0")
                    break
            except (TypeError, ValueError):
                pass
        if not name and shutil.which("xprop"):
            try:
                fields = subprocess.check_output(
                    ["xprop", "-id", hex(xid), "_NET_WM_NAME", "WM_NAME"],
                    timeout=.3, stderr=subprocess.DEVNULL).decode("utf-8", "replace")
                name = next((line.split(" = ", 1)[1].strip('"') for line in fields.splitlines()
                             if " = " in line), "")
            except (OSError, subprocess.SubprocessError):
                pass
        title = name or f"Window 0x{xid:x}"
        output.append((title[:46], {"xid": xid}, client))
    return output


def copy_clip(path):
    if os.environ.get("WAYLAND_DISPLAY") and shutil.which("wl-copy"):
        cmd = ["wl-copy", "--type", "text/uri-list"]
    elif os.environ.get("DISPLAY") and shutil.which("xclip"):
        cmd = ["xclip", "-selection", "clipboard", "-t", "text/uri-list"]
    else:
        return False
    try:
        # Clipboard owners can outlive the UI. Do not retain Rust's pipe descriptors.
        return subprocess.run(cmd, input=(path.as_uri()+"\r\n").encode(),
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=3).returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


CSS = b"""
.rr, .rr > box { background: #19191b; color: #fafafa; }
.rr label, .rr checkbutton, .rr radiobutton { color: #f0f0f1; }
.rr label.hint { color: #b6b6bd; font-size: 0.9em; }
.rr button { background: #29292d; color: #eee; padding: 6px 10px;
             border: 1px solid #414145; border-radius: 9px;
             box-shadow: none; text-shadow: none; }
.rr button:hover { background: #353538; }
.rr button:checked { background: #40251b; border-color: #ff6a30; }
.rr button:checked label { color:#ff8952; }
.rr button.record { background: linear-gradient(110deg, #ff9046, #ff622b);
                    border: none; font-weight: bold; padding: 12px; }
.rr button.record label, .rr button.record { color: #18181a; }
.rr button.record:hover { background: #ff8c56; }
.rr button:disabled label, .rr label:disabled { color: #8d8d94; }
.rr switch:checked { background: #ec5829; border-color:#ff733a; }
.rr .panel { background: #242426; border: 1px solid #36363a; border-radius: 12px; padding: 9px 13px; }
.rr check:checked { background:#ec5829; }
"""


def box(vertical=False, spacing=8):
    return Gtk.Box(orientation=Gtk.Orientation.VERTICAL if vertical else Gtk.Orientation.HORIZONTAL,
                   spacing=spacing)


def action(title, callback, style=None):
    item = Gtk.Button(label=title)
    item.connect("clicked", callback)
    if style:
        item.get_style_context().add_class(style)
    return item


def combo(labels, index):
    widget = Gtk.ComboBoxText()
    for label in labels:
        widget.append_text(label)
    widget.set_active(index)
    return widget


def hint(text, width=48):
    label = Gtk.Label(label=text)
    label.set_line_wrap(True)
    label.set_max_width_chars(width)
    label.set_justify(Gtk.Justification.CENTER)
    label.get_style_context().add_class("hint")
    return label


def flag(text, enabled):
    widget = Gtk.CheckButton(label=text)
    widget.set_active(enabled)
    return widget


def logo(widget, ctx):
    ctx.set_source_rgb(1, .41, .18)
    ctx.arc(16, 16, 15, 0, 6.29)
    ctx.rectangle(16, 28, 17, 3)
    ctx.fill()
    ctx.set_source_rgb(.098, .098, .106)
    for x, y in ((16, 7), (25, 14), (22, 23), (10, 23), (7, 14)):
        ctx.arc(x, y, 3.8, 0, 6.29)
        ctx.fill()
    ctx.arc(16, 16, 1.6, 0, 6.29)
    ctx.fill()


class Desktop:
    widths, rates, caps = (1280, 1920, 2560, 3840), (30, 60), (0, 5, 10, 25, 50)

    def __init__(self):
        self.state = "idle"
        self.fd = self.graph = self.picker = self.last = self.tray = None
        self.timer = self.finalizer = self.poll = self.bar = None
        self.quitting = self.held = self.pressed = self.global_key = False
        self.mode = 0
        self.sources = []
        self.xkey = None
        self.x11 = bool(os.environ.get("DISPLAY")) and not os.environ.get("WAYLAND_DISPLAY")
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        self.portal = Portal(self.bus, CAST, self.reset)
        self.keys = Portal(self.bus, KEYS, self.key_failed)
        width, fps, mb, cursor, auto, hold, capsule = map(int, rust("OPTIONS").split())
        self.window = Gtk.Window(title="RustReel")
        self.window.get_style_context().add_class("rr")
        self.window.set_resizable(False)
        self.window.set_position(Gtk.WindowPosition.CENTER)
        self.window.connect("delete-event", self.close)
        self.window.connect("key-press-event", self.key)
        self.window.connect("key-release-event", self.key)
        self.window.connect("focus-out-event", self.lost_focus)
        css = Gtk.CssProvider()
        css.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), css,
                                                 Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        self.body = box(True, 12)
        self.body.set_border_width(21)
        self.body.set_size_request(405, -1)
        self.window.add(self.body)
        heading = box()
        icon = Gtk.DrawingArea()
        icon.set_size_request(34, 34)
        icon.connect("draw", logo)
        heading.add(icon)
        title = Gtk.Label()
        title.set_markup('<span size="xx-large" weight="bold">RustReel</span>')
        heading.add(title)
        self.settings = Gtk.MenuButton(label="•••")
        self.settings.set_tooltip_text("Recording options")
        heading.pack_end(self.settings, False, False, 0)
        heading.pack_end(action("Recordings", self.folder), False, False, 0)
        self.body.add(heading)

        pop = Gtk.Popover.new(self.settings)
        prefs = box(True, 10)
        prefs.set_border_width(14)
        self.hold = flag("Hold shortcut to record", hold)
        self.capsule = flag("Show floating controls when possible", capsule)
        self.auto = flag("Copy file after recording", auto)
        for widget in (self.hold, self.capsule, self.auto):
            prefs.add(widget)
        if self.x11:
            self.portal_choice = flag("Use system picker (PipeWire)", False)
            self.portal_choice.connect("toggled", self.refresh)
            prefs.add(self.portal_choice)
        else:
            prefs.add(action("Set global shortcut…", self.bind))
        prefs.add(action("Quit RustReel", self.quit))
        pop.add(prefs)
        prefs.show_all()
        self.settings.set_popover(pop)

        self.controls = box(True, 10)
        self.body.add(self.controls)
        modes = box()
        modes.set_homogeneous(True)
        self.modes = []
        for i, caption in enumerate(("Display", "Window", "Region")):
            item = Gtk.RadioButton.new_with_label_from_widget(self.modes[0] if i else None, caption)
            item.set_mode(False)
            item.set_size_request(-1, 48)
            item.connect("toggled", self.change_mode, i)
            modes.add(item)
            self.modes.append(item)
        self.controls.add(modes)
        self.source_row = box()
        self.source = Gtk.ComboBoxText()
        self.source.get_cells()[0].set_property("ellipsize", 3)
        self.source_row.pack_start(self.source, True, True, 0)
        self.reload = action("↻", self.refresh)
        self.reload.set_tooltip_text("Refresh displays and windows")
        self.source_row.add(self.reload)
        self.choose = action("Choose…", lambda *_: self.prepare(False))
        self.source_row.add(self.choose)
        self.controls.add(self.source_row)
        switches = box(True, 8)
        switches.get_style_context().add_class("panel")
        for field, caption, enabled in (("audio", "System audio", False),
                                        ("mic", "Microphone", False), ("cursor", "Cursor", cursor)):
            row = box()
            row.add(Gtk.Label(label=caption))
            toggle = Gtk.Switch()
            toggle.set_active(enabled)
            row.pack_end(toggle, False, False, 0)
            setattr(self, field, toggle)
            switches.add(row)
        self.controls.add(switches)
        quality = box()
        self.cap = combo(["No limit", "5 MB", "10 MB", "25 MB", "50 MB"], self.caps.index(mb))
        self.quality = combo(["720p", "1080p", "1440p", "4K"], self.widths.index(width))
        self.rate = combo(["30 fps", "60 fps"], self.rates.index(fps))
        quality.add(hint("MP4"))
        for item in (self.cap, self.quality, self.rate):
            quality.pack_start(item, True, True, 0)
        self.controls.add(quality)
        self.status = hint("Choose a source to record.")
        self.body.add(self.status)
        self.shortcuts = hint("Ctrl + Shift + R    ·    when focused")
        self.body.add(self.shortcuts)
        self.button = action("Record", self.toggle, "record")
        self.body.add(self.button)
        self.review = box()
        self.review.set_homogeneous(True)
        for title, callback in (("Play", self.play), ("Copy file", self.copy), ("Show file", self.reveal)):
            self.review.add(action(title, callback))
        self.body.add(self.review)
        self.window.show_all()
        self.review.hide()
        if self.x11:
            try:
                self.xkey = XShortcut(self.shortcut)
                self.key_bound("Ctrl + Shift + R")
            except Exception:
                self.shortcuts.set_text("Shortcut unavailable   ·   use Record")
        self.install_tray()
        self.refresh()

    def install_tray(self):
        import cairo
        surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 34, 34)
        logo(None, cairo.Context(surface))
        icon = Gdk.pixbuf_get_from_surface(surface, 0, 0, 34, 34)
        self.window.set_icon(icon)
        # A legacy XEmbed tray is optional. Never hide the window on close
        # unless a host has actually embedded this icon.
        if self.x11 and hasattr(Gtk, "StatusIcon"):
            self.tray = Gtk.StatusIcon.new_from_pixbuf(icon)
            self.tray.set_tooltip_text("RustReel")
            self.tray.connect("activate", lambda *_: self.window.present())
            self.tray.connect("popup-menu", self.tray_menu)
            self.tray.set_visible(True)

    def tray_menu(self, icon, button, timestamp):
        menu = Gtk.Menu()
        caption = "Stop" if self.state == "active" else "Record"
        for name, callback in [(caption, self.toggle), ("Open recordings", self.folder),
                               ("Quit RustReel", self.quit)]:
            entry = Gtk.MenuItem(label=name)
            entry.connect("activate", callback)
            if name == caption:
                entry.set_sensitive(self.state in ("idle", "ready", "active"))
            menu.append(entry)
        self.tray_popup = menu
        menu.show_all()
        menu.popup(None, None, Gtk.StatusIcon.position_menu, icon, button, timestamp)

    def direct(self):
        return self.x11 and not self.portal_choice.get_active()

    def change_mode(self, widget, mode):
        if widget.get_active():
            self.mode = mode
            self.refresh()

    def refresh(self, *_):
        direct = self.direct()
        self.source.set_visible(direct)
        self.reload.set_visible(direct)
        self.choose.set_visible(not direct or self.mode == 2)
        self.choose.set_label("Select area…" if self.mode == 2 else "Choose source…")
        self.source.remove_all()
        self.sources = []
        if direct:
            try:
                self.sources = x11_sources(self.window, self.mode)
                for title, *_ in self.sources:
                    self.source.append_text(title)
                self.source.set_active(0)
                if self.mode == 1:
                    self.status.set_text("Keep the window visible and unobstructed on X11.")
            except Exception as error:
                self.status.set_text(str(error))
        else:
            self.status.set_text("Choose a source first to use hold-to-record.")
        self.button.set_sensitive(not direct or bool(self.sources))

    def options(self):
        return [self.widths[self.quality.get_active()], self.rates[self.rate.get_active()],
                self.caps[self.cap.get_active()]] + [int(widget.get_active()) for widget in
                (self.cursor, self.auto, self.hold, self.capsule)]

    def save_preferences(self):
        try:
            rust("SAVE " + " ".join(map(str, self.options())))
        except RuntimeError as error:
            self.status.set_text("Settings not saved. " + str(error))

    def launch(self, path):
        try:
            Gio.AppInfo.launch_default_for_uri(path.as_uri(), None)
        except Exception as error:
            self.status.set_text(str(error))

    def folder(self, *_):
        try:
            ROOT.mkdir(exist_ok=True)
            self.launch(ROOT)
        except OSError as error:
            self.status.set_text(str(error))

    def play(self, *_):
        if self.last:
            self.launch(self.last)

    def reveal(self, *_):
        if self.last:
            try:
                self.bus.call_sync("org.freedesktop.FileManager1", "/org/freedesktop/FileManager1",
                                   "org.freedesktop.FileManager1", "ShowItems",
                                   V("(ass)", ([self.last.as_uri()], "")), None,
                                   Gio.DBusCallFlags.NONE, 1500, None)
            except GLib.Error:
                self.launch(self.last.parent)

    def copy(self, *_):
        if self.last:
            ok = self.last.is_file() and copy_clip(self.last)
            self.status.set_text("Copied." if ok else "Cannot copy. Install xclip or wl-clipboard.")

    def bind(self, *_):
        self.keys.close()
        try:
            self.keys.shortcuts(self.shortcut, self.key_bound)
        except Exception as error:
            self.key_failed(str(error))

    def key_bound(self, description):
        self.global_key = True
        self.shortcuts.set_text(description + "    ·    global shortcut")

    def key_failed(self, message):
        self.keys.close()
        self.global_key = False
        self.shortcuts.set_text("Ctrl + Shift + R   ·   when focused")
        self.status.set_text(message)

    def key(self, widget, event):
        if event.keyval == Gdk.KEY_Escape and self.state in ("selecting", "ready"):
            self.reset("Selection canceled.")
            return True
        if self.global_key or event.keyval not in (Gdk.KEY_R, Gdk.KEY_r):
            return False
        mask = Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.SHIFT_MASK
        down = event.type == Gdk.EventType.KEY_PRESS
        if event.state & mask == mask or (not down and self.pressed):
            self.shortcut(down)
            return True
        return False

    def lost_focus(self, *_):
        if not self.global_key and self.pressed:
            self.shortcut(False)
        return False

    def shortcut(self, down):
        if self.pressed == down:
            return
        self.pressed = down
        if not down:
            if self.held:
                self.held = False
                if self.state == "active":
                    self.toggle()
                elif self.state == "selecting":
                    self.reset("Hold the shortcut until recording starts.")
            return
        if self.state in ("idle", "ready"):
            self.held = self.hold.get_active()
            if self.held and self.state == "idle" and (not self.direct() or self.mode == 2):
                self.held = False
                self.window.present()
                self.prepare(False)
                return
        if self.state in ("idle", "ready", "active"):
            self.toggle()


    def toggle(self, *_):
        try:
            if self.state == "active":
                self.state = "saving"
                self.button.set_sensitive(False)
                self.button.set_label("Saving…")
                self.end_timer()
                rust("STOP")
                self.graph.stop()
                self.finalizer = GLib.timeout_add_seconds(20, self.timeout)
            elif self.state == "idle":
                self.prepare(True)
            elif self.state == "ready":
                self.record()
            elif self.state == "selecting":
                self.reset("Selection canceled.")
        except Exception as error:
            self.reset(str(error))

    def prepare(self, start):
        if self.state != "idle":
            return
        try:
            self.save_preferences()
            self.start_now = start
            self.state = "selecting"
            self.controls.set_sensitive(False)
            self.settings.set_sensitive(False)
            self.review.hide()
            self.button.set_label("Cancel")
            self.status.set_text("Preparing source…")
            if self.direct():
                index = self.source.get_active()
                if not 0 <= index < len(self.sources):
                    raise RuntimeError("Refresh and select a source.")
                _, props, client = self.sources[index]
                if client is not None and (client.is_destroyed() or not client.is_visible()):
                    raise RuntimeError("That window is unavailable. Refresh the list.")
                self.client = client
                self.offset = props.get("startx", 0), props.get("starty", 0)
                if self.mode == 2:
                    self.window.iconify()
                self.probe("ximagesrc", dict(props, **{"show-pointer": self.cursor.get_active(),
                                                       "use-damage": False}))
            else:
                self.status.set_text("Select a source in the system picker.")
                self.portal.create(self.created, self.portal_closed)
        except Exception as error:
            self.reset(str(error))

    def portal_closed(self):
        if self.state == "active":
            self.toggle()
        elif self.state in ("ready", "selecting"):
            self.reset("Session ended.")

    def created(self):
        def prop(name):
            return self.bus.call_sync(SERVICE, OBJECT, "org.freedesktop.DBus.Properties", "Get",
                                      V("(ss)", (CAST, name)), None,
                                      Gio.DBusCallFlags.NONE, 5000, None).unpack()[0]

        kind = 2 if self.mode == 1 else 1
        if not prop("AvailableSourceTypes") & kind:
            raise RuntimeError("This portal cannot capture the chosen source type.")
        options = {"types": V("u", kind), "multiple": V("b", False)}
        cursor = 2 if self.cursor.get_active() else 1
        try:
            modes = prop("AvailableCursorModes")
        except GLib.Error:
            modes = 1
        if not (modes & cursor):
            raise RuntimeError("This portal cannot apply the selected cursor setting.")
        if modes != 1:
            options["cursor_mode"] = V("u", cursor)
        self.portal.request("SelectSources", "(oa{sv})", (self.portal.session,), options, self.selected)

    def selected(self, _):
        self.portal.request("Start", "(osa{sv})", (self.portal.session, ""), {}, self.capture)

    def capture(self, result):
        node, metadata = result["streams"][0]
        if metadata.get("source_type", 2 if self.mode == 1 else 1) != (2 if self.mode == 1 else 1):
            raise RuntimeError("The portal returned a different source type.")
        handle, fds = self.bus.call_with_unix_fd_list_sync(
            SERVICE, OBJECT, CAST, "OpenPipeWireRemote", V("(oa{sv})", (self.portal.session, {})),
            None, Gio.DBusCallFlags.NONE, 10000, None, None)
        self.fd = fds.get(handle.unpack()[0])
        props = {"fd": self.fd, "do-timestamp": False, "provide-clock": False}
        if metadata.get("pipewire-serial"):
            props["target-object"] = str(metadata["pipewire-serial"])
        else:
            props["path"] = str(node)
        self.probe("pipewiresrc", props)

    def probe(self, source, props):
        factory = PortalGraph if source == "pipewiresrc" else CaptureGraph
        self.graph = factory(source, props, self.mode == 2, self.on_message, self.options()[1])
        self.deadline = time.monotonic() + 12
        self.poll = GLib.timeout_add(45, self.snapshot)

    def snapshot(self):
        try:
            sample = self.graph.snapshot()
            if sample is None:
                if time.monotonic() < self.deadline:
                    return True
                raise RuntimeError("No frames from this source.")
            self.poll = None
            self.graph.detach_preview()
            if self.mode == 2:
                self.picker = RegionPicker(sample, self.graph.size, self.chosen)
            else:
                self.chosen((0, 0, *self.graph.size))
        except Exception as error:
            self.poll = None
            self.reset(str(error))
        return False

    def chosen(self, rect):
        if self.picker:
            self.picker.dialog.destroy()
            self.picker = None
        if rect is None:
            self.reset("Selection canceled.")
            return
        self.rect = rect
        self.state = "ready"
        if self.start_now:
            self.toggle()
        else:
            self.window.present()
            self.button.set_label("Record")
            self.status.set_text(f"Ready   ·   {rect[2]} × {rect[3]}   ·   Esc to change source")

    def record(self):
        width, self.fps, self.mb, *_ = self.options()
        self.size = tuple(map(int, rust(f"SIZE {self.rect[2]} {self.rect[3]} {width}").split()))
        devices = audio_devices(self.audio.get_active(), self.mic.get_active())
        self.has_audio = bool(devices)
        self.auto_copy = self.auto.get_active()
        self.file = Path(rust("BEGIN " + time.strftime("%Y-%m-%d_%H-%M-%S")))
        if not self.held or self.global_key:
            self.window.iconify()
        self.graph.record(self.file, self.rect, self.size, self.fps, devices)
        rust("START")
        self.state = "active"
        self.since = time.monotonic()
        self.button.set_label("Stop")
        self.show_bar()
        self.tick()
        self.timer = GLib.timeout_add(250, self.tick)

    def show_bar(self):
        if not self.capsule.get_active():
            return
        # Never put a floating control over the selected pixels. On Wayland,
        # only a window stream is guaranteed to exclude another application.
        position = None
        if self.direct():
            if self.mode == 1:
                area = self.client.get_frame_extents()
                x, y, w, h = area.x, area.y, area.width, area.height
            else:
                x, y, w, h = self.rect
                scale = self.window.get_scale_factor()
                x, y = (self.offset[0]+x)//scale, (self.offset[1]+y)//scale
                w, h = (w+scale-1)//scale, (h+scale-1)//scale
            display = Gdk.Display.get_default()
            for i in range(display.get_n_monitors()):
                area = display.get_monitor(i).get_workarea()
                for left in (area.x+12, area.x+area.width-302):
                    for top in (area.y+12, area.y+area.height-82):
                        if left+290 < x or top+70 < y or left > x+w or top > y+h:
                            position = (left, top)
            if position is None:
                return
        elif self.mode != 1:
            return
        self.bar = Gtk.Window(title="RustReel · Stop")
        self.bar.get_style_context().add_class("rr")
        self.bar.set_decorated(False)
        self.bar.set_resizable(False)
        self.bar.set_skip_taskbar_hint(True)
        self.bar.set_keep_above(True)
        row = box()
        row.set_border_width(7)
        self.clock = Gtk.Label()
        row.add(self.clock)
        row.add(action("Stop", self.toggle, "record"))
        self.bar.add(row)
        self.bar.add_events(Gdk.EventMask.BUTTON_PRESS_MASK)
        self.bar.connect("button-press-event", lambda w, e:
                         w.begin_move_drag(e.button, int(e.x_root), int(e.y_root), e.time))
        self.bar.connect("delete-event", lambda *_: (self.toggle(), True)[1])
        if position:
            self.bar.move(*position)
        self.bar.show_all()

    def tick(self):
        seconds = int(time.monotonic() - self.since)
        try:
            size = self.file.stat().st_size/1_000_000
        except OSError:
            size = 0
        text = "●   %02d:%02d    %.1f MB" % (*divmod(seconds, 60), size)
        self.window.set_title("RustReel  ·  " + text)
        self.status.set_text(text)
        if self.tray:
            self.tray.set_tooltip_text("RustReel  ·  " + text)
        if self.bar:
            self.clock.set_text(text)
        if self.direct() and self.mode == 1 and self.client.is_destroyed():
            self.toggle()
            return False
        return True

    def end_timer(self):
        if self.timer:
            GLib.source_remove(self.timer)
            self.timer = None
        if self.bar:
            self.bar.destroy()
            self.bar = None

    def timeout(self):
        self.finalizer = None
        self.reset("Save incomplete. Check Recordings.")
        return False

    def on_message(self, bus, message):
        if self.graph is None or bus != self.graph.bus:
            return
        if message.type == Gst.MessageType.ERROR:
            self.reset(error_message(message))
        elif message.type == Gst.MessageType.EOS:
            try:
                if self.state not in ("active", "saving"):
                    self.reset("Source ended.")
                    return
                if self.state == "active":
                    rust("STOP")
                self.state = "saving"
                self.release()
                self.last = Path(rust("FINISH"))
                self.button.set_sensitive(False)
                self.status.set_text("Preparing share copy…" if self.mb else "Checking MP4…")
                threading.Thread(target=self.export, daemon=True).start()
            except Exception as error:
                self.reset(str(error))

    def export(self):
        try:
            result = share_file(self.last, self.size, self.fps, self.mb, self.has_audio, rust)
            copied = self.auto_copy and copy_clip(result)
            text = f"Saved   ·   {result.stat().st_size / 1e6:.2f} MB"
            if self.auto_copy:
                text += "   ·   Copied" if copied else "   ·   Copy unavailable"
            GLib.idle_add(self.saved, result, text)
        except Exception as error:
            GLib.idle_add(self.saved, self.last, f"Original saved. {error} Clipboard unchanged.")

    def saved(self, path, text):
        self.last = path
        self.reset(text)
        return False

    def release(self):
        self.end_timer()
        for source in (self.poll, self.finalizer):
            if source:
                GLib.source_remove(source)
        self.poll = self.finalizer = None
        if self.picker:
            self.picker.dialog.destroy()
            self.picker = None
        if self.graph:
            self.graph.close()
            self.graph = None
        if self.fd is not None:
            try:
                os.close(self.fd)
            except OSError:
                pass
            self.fd = None
        self.portal.close()

    def reset(self, text=""):
        self.release()
        rust("ABORT")
        self.state = "idle"
        self.held = False
        if self.quitting:
            self.quit()
            return
        self.settings.set_sensitive(True)
        self.controls.set_sensitive(True)
        self.button.set_sensitive(True)
        self.button.set_label("Record")
        self.status.set_text(text)
        self.window.set_title("RustReel")
        if self.tray:
            self.tray.set_tooltip_text("RustReel")
        self.review.set_visible(self.last is not None)
        self.window.deiconify()
        self.window.present()

    def close(self, *_):
        if self.tray is not None and self.tray.is_embedded() and self.state == "idle":
            self.window.hide()
            return True
        self.quit()
        return True

    def quit(self, *_):
        self.quitting = True
        if self.state == "active":
            self.toggle()
        elif self.state == "idle":
            self.save_preferences()
            self.keys.close()
            if self.xkey:
                self.xkey.close()
            if self.tray:
                self.tray.set_visible(False)
            Gtk.main_quit()
        elif self.state != "saving":
            self.reset()


if __name__ == "__main__":
    Gst.init(None)
    desktop = Desktop()
    Gtk.main()
