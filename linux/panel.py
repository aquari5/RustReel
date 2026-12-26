"""Drawing and layout for the floating GTK controls. No capture logic."""
import math

CSS = b"""
window.rr { background-color: transparent; box-shadow: none; }
.rr-frame {
  background: #f9f9fa; color: #242426; border: 1px solid #d5d5d8;
  border-radius: 24px; padding: 0;
}
.rr-frame.dark { background: #262628; color: #f7f7f8; border-color: #49494b; }
.rr-frame label, .rr-frame button {
  font-size: 13px; font-weight: 500; color: #242426; text-shadow: none;
}
.rr-frame.dark label, .rr-frame.dark button { color: #f7f7f8; }
.rr-frame button, .rr-frame radiobutton, .rr-frame radio {
  margin: 0; padding: 0; min-height: 0; min-width: 0; border-radius: 12px;
  background: transparent; border: 0; box-shadow: none; outline-offset: -2px;
}
.rr-frame button:hover, .rr-frame radio:hover { background: rgba(0,0,0,.06); }
.rr-frame button:checked, .rr-frame button:active { background: rgba(0,0,0,.10); }
.rr-frame.dark button:hover { background: rgba(255,255,255,.09); }
.rr-frame.dark button:checked, .rr-frame.dark button:active { background: rgba(255,255,255,.13); }
.rr-frame button.audio { color: #757579; }
.rr-frame.dark button.audio { color: #b0b0b4; }
.rr-frame button.audio:checked { color: #242426; }
.rr-frame.dark button.audio:checked { color: #f7f7f8; }
.rr-frame button:disabled { opacity: .48; }
.rr-frame separator { min-width: 1px; min-height: 1px; background: rgba(0,0,0,.13); }
.rr-frame.dark separator { background: rgba(255,255,255,.15); }
.rr-frame button.primary { background: #202022; border-radius: 22px; }
.rr-frame button.primary label { color: white; font-size: 14px; font-weight: 600; }
.rr-frame.dark button.primary { background: #f9f9fa; }
.rr-frame.dark button.primary label { color: #171719; }
.rr-frame button.primary:hover { background: #38383c; }
.rr-frame.dark button.primary:hover { background: #dfdfe2; }
.rr-frame button.primary:active { opacity: .80; }
.rr-frame button.stop, .rr-frame.dark button.stop { background: #f44337; border-radius: 18px; }
.rr-frame button.stop:hover { background: #dc3126; }
.rr-frame label.timer { font-weight: 600; font-size: 14px; }
.rr-frame label.status { font-weight: 500; font-size: 13px; }
.rr-options label { font-size: 13px; }
.rr-options .subtle { opacity: .72; font-size: 12px; }
.rr-options button { border-radius: 9px; }
"""


def box(vertical=False, spacing=8):
    return Gtk.Box(orientation=Gtk.Orientation.VERTICAL if vertical else Gtk.Orientation.HORIZONTAL,
                   spacing=spacing)


def action(title, callback, style=None):
    item = Gtk.Button(label=title) if title else Gtk.Button()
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


def flag(text, enabled):
    widget = Gtk.CheckButton(label=text)
    widget.set_active(enabled)
    return widget


def name_control(widget, name, tip=None):
    widget.get_accessible().set_name(name)
    widget.set_tooltip_text(tip or name)


def size(widget, width, height=38):
    widget.set_size_request(width, height)
    widget.set_valign(Gtk.Align.CENTER)
    return widget


def split():
    line = size(Gtk.Separator(orientation=Gtk.Orientation.VERTICAL), 1, 25)
    line.set_margin_start(7)
    line.set_margin_end(7)
    return line


def symbol(button, icon, length=22):
    """Draw at the surface's logical scale so icons also stay crisp on HiDPI."""
    def draw(area, ctx):
        state = button.get_state_flags()
        on = bool(state & Gtk.StateFlags.CHECKED)
        Gdk.cairo_set_source_rgba(ctx, button.get_style_context().get_color(state))
        ctx.translate((area.get_allocated_width()-length)/2, (area.get_allocated_height()-length)/2)
        ctx.scale(length/22, length/22)
        ctx.set_line_cap(1)
        ctx.set_line_join(1)
        ctx.set_line_width(1.7)

        def line(*points):
            ctx.move_to(*points[0])
            for point in points[1:]:
                ctx.line_to(*point)
            ctx.stroke()

        def dot(x, y, radius):
            ctx.arc(x, y, radius, 0, math.tau)
            ctx.fill()

        def rounded(x, y, w, h, r, fill=False):
            ctx.new_sub_path()
            for i, (a, b) in enumerate(((x+w-r, y+r), (x+w-r, y+h-r), (x+r, y+h-r), (x+r, y+r))):
                ctx.arc(a, b, r, (i-1)*math.pi/2, i*math.pi/2)
            ctx.close_path()
            ctx.fill() if fill else ctx.stroke()

        if icon == "display":
            rounded(1.8, 3.2, 18.4, 12.5, 1.6)
            line((11, 16), (11, 19))
            line((7.5, 19), (14.5, 19))
        elif icon == "window":
            rounded(2, 4, 18, 14, 2.7)
            for x in (5, 8, 11):
                dot(x, 7.3, .8)
        elif icon == "region":
            for _ in range(4):
                ctx.move_to(3, 7)
                ctx.line_to(3, 5)
                ctx.arc(5, 5, 2, math.pi, 1.5*math.pi)
                ctx.line_to(7, 3)
                ctx.stroke()
                ctx.translate(22, 0)
                ctx.rotate(math.pi/2)
        elif icon == "sound":
            if on:
                line((11.3, 3.7), (6.2, 8), (2.5, 8), (2.5, 14), (6.2, 14), (11.3, 18.3), (11.3, 3.7))
                for radius in (5, 9):
                    ctx.arc(10.5, 11, radius, -.72, .72)
                    ctx.stroke()
            else:
                line((9, 6), (12, 3.7), (12, 9))
                line((5, 8), (3, 8), (3, 14), (6.5, 14), (12, 18.3), (12, 15))
                line((3, 3), (19, 19))
        elif icon == "mic":
            if on:
                rounded(8, 2, 6, 12, 3)
                ctx.arc(11, 10.5, 6.5, 0, math.pi)
                ctx.stroke()
            else:
                line((3, 3), (19, 19))
                ctx.arc(11, 5, 3, 3.35, math.tau)
                ctx.line_to(14, 10.5)
                ctx.stroke()
                ctx.arc(11, 11, 3, 1.62, 3.65)
                ctx.stroke()
                for a, b in ((0, .39), (1.13, math.pi)):
                    ctx.arc(11, 10.5, 6.5, a, b)
                    ctx.stroke()
            line((11, 17), (11, 20))
            line((7.7, 20), (14.3, 20))
        elif icon == "down":
            ctx.set_line_width(3)
            line((4, 8), (11, 15), (18, 8))
        elif icon == "close":
            ctx.set_source_rgba(.55, .55, .57, .22)
            dot(11, 11, 9)
            Gdk.cairo_set_source_rgba(ctx, button.get_style_context().get_color(state))
            ctx.set_line_width(1.45)
            line((8, 8), (14, 14))
            line((14, 8), (8, 14))
        elif icon == "success":
            ctx.set_source_rgb(.19, .76, .39)
            dot(11, 11, 10)
            ctx.set_source_rgb(.05, .2, .10)
            ctx.set_line_width(2)
            line((6.5, 11), (9.5, 14), (15.5, 7.5))
        elif icon == "play":
            ctx.move_to(5.5, 3.5)
            ctx.line_to(18.5, 11)
            ctx.line_to(5.5, 18.5)
            ctx.close_path()
            ctx.fill()
        elif icon == "copy":
            rounded(3, 7, 11.5, 13, 2.2)
            line((7, 4.5), (7, 2), (18.5, 2), (18.5, 15), (17, 15))
        elif icon == "folder":
            line((2, 18), (2, 4), (8, 4), (10.3, 6.3), (20, 6.3), (20, 18), (2, 18))
            line((2, 9), (20, 9))
        elif icon == "dismiss":
            line((6, 6), (16, 16))
            line((16, 6), (6, 16))
        elif icon == "stop":
            ctx.set_source_rgb(1, 1, 1)
            rounded(5, 5, 12, 12, 2.5, True)
        elif icon == "record":
            ctx.set_source_rgb(1, .30, .20)
            if button.get_label() == "Stop":
                rounded(3, 3, 16, 16, 3, True)
            else:
                dot(11, 11, 9)
        return False

    area = Gtk.DrawingArea()
    area.set_size_request(length, length)
    area.connect("draw", draw)
    button.connect("state-flags-changed", lambda *_: area.queue_draw())
    return area


def tool(widget, icon, name):
    size(widget, 38)
    widget.add(symbol(widget, icon))
    name_control(widget, name)
    return widget


def arrow_button(widget, title, width):
    content = box(spacing=6)
    content.set_halign(Gtk.Align.CENTER)
    label = Gtk.Label(label=title)
    label.set_ellipsize(2)  # Middle, including for long window titles
    label.set_max_width_chars(16)
    content.add(label)
    content.add(symbol(widget, "down", 11))
    widget.add(content)
    size(widget, width)
    return label


def round_window(window, frame):
    """Use a native X11 shape if the window manager has no alpha compositor."""
    import cairo
    window.set_decorated(False)
    window.set_resizable(False)
    window.set_keep_above(True)
    window.get_style_context().add_class("rr")
    frame.get_style_context().add_class("rr-frame")
    screen = window.get_screen()
    visual = screen.get_rgba_visual()
    if visual:
        window.set_visual(visual)

    def shape(widget, rect):
        if screen.is_composited() and visual:
            return
        surface = widget.get_window()
        if surface is None:
            return
        r = min(23, rect.height//2)
        region = cairo.Region(cairo.RectangleInt(0, r, rect.width, rect.height-2*r))
        for y in range(r):
            left = round(r - math.sqrt(r*r - (r-y-.5)**2))
            for top in (y, rect.height-y-1):
                region.union(cairo.RectangleInt(left, top, rect.width-2*left, 1))
        surface.shape_combine_region(region, 0, 0)
    window.connect("size-allocate", shape)
    window.add_events(Gdk.EventMask.BUTTON_PRESS_MASK)

    def drag(widget, event):
        if event.button == 1 and event.window == widget.get_window():
            widget.begin_move_drag(1, int(event.x_root), int(event.y_root), event.time)
            return True
        return False
    window.connect("button-press-event", drag)
    window.add(frame)


def apply_palette(frame):
    settings = Gtk.Settings.get_default()
    theme = settings.get_property("gtk-theme-name").lower()
    dark = settings.get_property("gtk-application-prefer-dark-theme") or "dark" in theme
    found, bg = frame.get_style_context().lookup_color("theme_bg_color")
    if dark or (found and bg.red + bg.green + bg.blue < 1.5):
        frame.get_style_context().add_class("dark")
    else:
        frame.get_style_context().remove_class("dark")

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
