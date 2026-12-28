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
            name = monitor.get_model()
            label = (name if name and name.lower() not in ("screen", "default")
                     else "Main display" if i == 0 else f"Display {i+1}")
            output.append((f"{label}   ·   {w} × {h}",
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
        self.body = box(True, 0)
        round_window(self.window, self.body)
        self.window.set_title("RustReel")
        self.window.connect("delete-event", self.close)
        self.window.connect("key-press-event", self.key)
        self.window.connect("key-release-event", self.key)
        self.window.connect("focus-out-event", self.lost_focus)
        css = Gtk.CssProvider()
        css.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), css,
                                                 Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        settings = Gtk.Settings.get_default()
        for prop in ("gtk-theme-name", "gtk-application-prefer-dark-theme"):
            settings.connect("notify::" + prop, lambda *_: GLib.idle_add(apply_palette, self.body))
        apply_palette(self.body)
        self.source_index = 0
        self.details = box(True, 0)
        self.body.add(self.details)
        info = box(spacing=4)
        info.set_size_request(-1, 57)
        info.set_margin_start(20)
        info.set_margin_end(12)
        self.success = symbol(info, "success", 24)
        self.success.set_margin_end(6)
        info.add(self.success)
        self.clip_detail = ""
        self.status = Gtk.Label(xalign=0)
        self.status.set_line_wrap(True)
        self.status.set_max_width_chars(40)
        self.status.set_ellipsize(3)
        self.status.set_lines(2)
        self.status.get_style_context().add_class("status")
        self.status.connect("notify::label", self.update_details)
        info.pack_start(self.status, True, True, 0)
        self.review = box(spacing=4)
        for label, icon, callback in (("Play", "play", self.play), ("Copy file", "copy", self.copy),
                                      ("Show file", "folder", self.reveal)):
            self.review.add(tool(action(None, callback), icon, label))
        self.review.add(split())
        info.add(self.review)
        self.dismiss = tool(action(None, self.hide_details), "dismiss", "Dismiss")
        info.add(self.dismiss)
        self.details.add(info)
        self.details.add(Gtk.Separator())
        self.details.show_all()
        self.details.hide()
        self.details.set_no_show_all(True)

        row = box(spacing=0)
        row.set_margin_start(6)
        row.set_margin_end(10)
        row.set_size_request(626, 62)
        self.body.add(row)
        row.add(tool(action(None, lambda *_: self.window.close()), "close", "Close panel (Esc)"))
        row.add(split())
        self.controls = box(spacing=0)
        row.pack_start(self.controls, True, True, 0)
        self.modes = []
        for i, caption in enumerate(("Display", "Window", "Region")):
            item = Gtk.RadioButton.new_from_widget(self.modes[0] if i else None)
            item.set_mode(False)
            item.connect("toggled", self.change_mode, i)
            item.set_margin_end(2)
            self.controls.add(tool(item, caption.lower(), caption))
            self.modes.append(item)
        self.choose = Gtk.Button()
        self.source_label = arrow_button(self.choose, "", 146)
        self.choose.connect("clicked", self.pick_source)
        self.controls.add(self.choose)
        self.controls.add(split())

        self.audio = tool(Gtk.ToggleButton(), "sound", "System audio")
        self.mic = tool(Gtk.ToggleButton(), "mic", "Microphone")
        for toggle, label in ((self.audio, "System audio"), (self.mic, "Microphone")):
            toggle.get_style_context().add_class("audio")
            toggle.connect("toggled", self.audio_hint, label)
            self.audio_hint(toggle, label)
            self.controls.add(toggle)
        self.controls.add(split())

        self.settings = Gtk.MenuButton()
        arrow_button(self.settings, "Options", 83)
        name_control(self.settings, "Recording options")
        self.controls.add(self.settings)
        self.preferences(width, fps, mb, cursor, auto, hold, capsule)
        self.button = size(action("Record", self.toggle, "primary"), 106, 42)
        dot = symbol(self.button, "record", 16)
        dot.set_margin_end(5)
        self.button.set_image(dot)
        self.button.set_always_show_image(True)
        self.button.set_margin_start(8)
        row.pack_end(self.button, False, False, 0)
        self.review.hide()
        if self.x11:
            screen = Gdk.Display.get_default()
            area = (screen.get_primary_monitor() or screen.get_monitor(0)).get_workarea()
            self.window.move(area.x + max(0, (area.width - 644)//2),
                             area.y + max(0, area.height - 100))
        self.window.show_all()
        self.window.set_focus(None)
        if self.x11:
            try:
                self.xkey = XShortcut(self.shortcut)
                self.key_bound("Ctrl + Shift + R")
            except Exception:
                self.shortcuts.set_text("Shortcut unavailable")
        self.install_tray()
        self.refresh()

    def preferences(self, width, fps, mb, cursor, auto, hold, capsule):
        pop = Gtk.Popover.new(self.settings)
        pop.set_position(Gtk.PositionType.TOP)
        self.options_popover = pop
        prefs = box(True, 10)
        prefs.set_border_width(15)
        prefs.get_style_context().add_class("rr-options")
        prefs.set_size_request(274, -1)
        title = Gtk.Label(xalign=0)
        title.set_markup("<b>Recording options</b>")
        prefs.add(title)
        self.shortcuts = Gtk.Label(label="Ctrl + Shift + R  ·  when focused", xalign=0)
        self.shortcuts.get_style_context().add_class("subtle")
        self.shortcuts.set_ellipsize(3)
        self.shortcuts.set_max_width_chars(34)
        prefs.add(self.shortcuts)
        prefs.add(Gtk.Separator())
        self.quality = combo(["720p", "1080p", "1440p", "4K"], self.widths.index(width))
        self.rate = combo(["30 fps", "60 fps"], self.rates.index(fps))
        self.cap = combo(["No limit", "5 MB", "10 MB", "25 MB", "50 MB"], self.caps.index(mb))
        for label, control in (("Resolution", self.quality), ("Frame rate", self.rate),
                               ("File size limit", self.cap)):
            row = box()
            row.add(Gtk.Label(label=label))
            control.set_size_request(126, -1)
            name_control(control, label)
            row.pack_end(control, False, False, 0)
            prefs.add(row)
        prefs.add(Gtk.Separator())
        for field, label, on in (("cursor", "Show cursor", cursor), ("capsule", "Floating timer", capsule),
                                 ("auto", "Copy after recording", auto), ("hold", "Hold shortcut to record", hold)):
            row = box()
            row.add(Gtk.Label(label=label))
            switch = Gtk.Switch()
            switch.set_active(on)
            name_control(switch, label)
            setattr(self, field, switch)
            row.pack_end(switch, False, False, 0)
            prefs.add(row)
        if self.x11:
            self.portal_choice = flag("Use system picker (PipeWire)", False)
            self.portal_choice.connect("toggled", self.refresh)
            prefs.add(self.portal_choice)
        else:
            prefs.add(action("Set global shortcut…", self.bind))
        prefs.add(Gtk.Separator())
        actions = box()
        actions.add(action("Open recordings", self.folder))
        actions.pack_end(action("Quit", self.quit), False, False, 0)
        prefs.add(actions)
        pop.add(prefs)
        prefs.show_all()
        self.settings.set_popover(pop)
        pop.connect("closed", lambda *_: self.save_preferences() if self.state == "idle" else None)

    def update_details(self, *_):
        message = self.status.get_text()
        self.status.set_tooltip_text(message or None)
        show = bool(message) and self.state not in ("active", "saving")
        self.details.set_visible(show)
        self.success.set_visible(bool(self.clip_detail and message.endswith("\n" + self.clip_detail)))
        self.review.set_visible(self.last is not None and self.state == "idle")
        self.dismiss.set_sensitive(self.state in ("idle", "ready"))
        if self.window.get_visible() and self.state in ('idle', 'ready'):
            self.window.resize(1, 1)

    def hide_details(self, *_):
        if self.state == "ready":
            self.reset()
        else:
            self.status.set_text("")

    def audio_hint(self, button, name):
        button.set_tooltip_text(name + (" — On" if button.get_active() else " — Off"))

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

    def refresh(self, *_, retain=False):
        direct = self.direct()
        props = self.sources[self.source_index][1] if retain and self.sources else None
        self.sources = []
        self.status.set_text("")
        if direct:
            try:
                self.sources = x11_sources(self.window, self.mode)
            except Exception as error:
                self.status.set_text(str(error))
            if not self.sources and not self.status.get_text():
                self.status.set_text("No sources found. Click the source to refresh.")
        self.select_source(next((i for i, entry in enumerate(self.sources) if entry[1] == props), 0))
        self.button.set_sensitive(not direct or bool(self.sources))

    def select_source(self, index):
        self.source_index = index
        if not self.direct():
            title = ("Choose display…", "Choose window…", "Select area…")[self.mode]
        elif not self.sources:
            title = "Refresh"
        elif self.mode == 2:
            title = "Select area…"
        else:
            title = self.sources[index][0]
        self.source_label.set_text(title.split("   ·   ")[0] if self.mode == 0 else title)
        tip = self.sources[index][0] if self.sources else title
        if self.mode == 1 and self.direct():
            tip += " — Keep this window visible on X11"
        name_control(self.choose, "Change source, " + title, tip)

    def pick_source(self, *_):
        if not self.direct():
            self.prepare(False)
            return
        self.refresh(retain=True)
        if not self.sources:
            return
        if self.mode == 2 and len(self.sources) == 1:
            self.prepare(False)
            return

        def pick(_, i):
            self.select_source(i)
            if self.mode == 2:
                self.prepare(False)

        self.source_menu = Gtk.Menu()
        for i, (title, *_) in enumerate(self.sources):
            item = Gtk.CheckMenuItem(label=title)
            item.set_draw_as_radio(True)
            item.set_active(i == self.source_index)
            item.connect("activate", pick, i)
            self.source_menu.append(item)
        self.source_menu.show_all()
        self.source_menu.popup_at_widget(self.choose, Gdk.Gravity.NORTH_WEST, Gdk.Gravity.SOUTH_WEST, None)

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
            if ok:
                self.report("Copied to clipboard")
            else:
                self.status.set_text("Cannot copy. Install xclip or wl-clipboard.")

    def bind(self, *_):
        self.keys.close()
        try:
            self.keys.shortcuts(self.shortcut, self.key_bound)
        except Exception as error:
            self.key_failed(str(error))

    def key_bound(self, description):
        self.global_key = True
        self.shortcuts.set_text(description + "    ·    global shortcut")
        self.button.set_tooltip_text(description)

    def key_failed(self, message):
        self.keys.close()
        self.global_key = False
        self.shortcuts.set_text("Ctrl + Shift + R   ·   when focused")
        self.status.set_text(message)

    def key(self, widget, event):
        if event.keyval == Gdk.KEY_Escape and self.state in ("selecting", "ready"):
            self.reset("Selection canceled.")
            return True
        if event.keyval == Gdk.KEY_Escape and self.state == "idle":
            if self.settings.get_active():
                self.options_popover.popdown()
            else:
                self.window.close()
            return True
        if event.keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter) and self.window.get_focus() is None:
            if self.button.get_sensitive():
                self.button.clicked()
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
                index = self.source_index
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
        self.last_second = None
        self.tick()
        # Only direct X11 window capture needs a fast liveness check.
        if self.state == "active":
            interval = 250 if self.direct() and self.mode == 1 else 1000
            self.timer = GLib.timeout_add(interval, self.tick)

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
        self.bar.set_skip_taskbar_hint(True)
        row = box(spacing=10)
        round_window(self.bar, row)
        apply_palette(row)
        row.set_size_request(208, 46)
        self.clock = Gtk.Label()
        self.clock.set_margin_start(14)
        self.clock.get_style_context().add_class("timer")
        row.add(self.clock)
        stop = action(None, self.toggle, "stop")
        size(stop, 32, 32)
        name_control(stop, "Stop recording")
        stop.add(symbol(stop, "stop", 19))
        stop.set_margin_end(6)
        row.pack_end(stop, False, False, 0)
        self.bar.connect("delete-event", lambda *_: (self.toggle(), True)[1])
        if position:
            self.bar.move(*position)
        self.bar.show_all()

    def tick(self):
        if self.state != "active":
            return False
        if self.direct() and self.mode == 1 and self.client.is_destroyed():
            self.toggle()
            return False
        seconds = int(time.monotonic() - self.since)
        if seconds == self.last_second:
            return True
        self.last_second = seconds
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
            self.clock.set_markup('<span foreground="#ff4939">●</span>' + text[1:])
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
                self.duration = max(0, round(time.monotonic() - self.since))
                self.button.set_sensitive(False)
                self.status.set_text("Preparing share copy…" if self.mb else "Checking MP4…")
                threading.Thread(target=self.export, daemon=True).start()
            except Exception as error:
                self.reset(str(error))

    def export(self):
        try:
            result = share_file(self.last, self.size, self.fps, self.mb, self.has_audio, rust)
            copied = self.auto_copy and copy_clip(result)
            title = "Copied to clipboard" if copied else "Recording saved"
            if self.auto_copy and not copied:
                title = "Saved. Use Copy file to retry."
            detail = "%02d:%02d   ·   %.2f MB   ·   MP4" % (
                *divmod(self.duration, 60), result.stat().st_size / 1e6)
            GLib.idle_add(self.saved, result, title, detail)
        except Exception as error:
            GLib.idle_add(self.saved, self.last, f"Original saved. {error} Clipboard unchanged.")

    def report(self, title):
        if self.clip_detail:
            self.status.set_markup(f"<b>{title}</b>\n<small>{self.clip_detail}</small>")
        else:
            self.status.set_text(title)

    def saved(self, path, text, detail=""):
        self.last = path
        self.clip_detail = detail
        self.reset(text)
        if detail and not self.quitting:
            self.report(text)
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
