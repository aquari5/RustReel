"""Loaded only in the ignored Rust desktop test, on a dedicated test display."""
import array
import json
import math

OUTPUT = ROOT.parent / "measurements.jsonl"


def log(*args):
    print(*args, file=sys.stderr, flush=True)


def until(predicate, seconds=10, message="Timed out"):
    deadline = time.monotonic() + seconds
    context = GLib.MainContext.default()
    while not predicate():
        if time.monotonic() >= deadline:
            raise AssertionError(f"{message} ({ui.state}, {ui.status.get_text()})")
        for _ in range(12):
            if not context.pending():
                break
            context.iteration(False)
        time.sleep(0.003)


def wait(duration):
    deadline = time.monotonic() + duration
    until(lambda: time.monotonic() >= deadline, duration + 2)


def shortcut(*keys):
    subprocess.run(["xdotool", *keys], check=True)


def measure(path):
    probe = subprocess.check_output(["ffprobe", "-v", "error", "-show_streams", "-show_format",
                                     "-of", "json", str(path)])
    return json.loads(probe)


def decode(clip, *options):
    return subprocess.check_output(["ffmpeg", "-nostdin", "-v", "error", "-xerror",
                                    "-i", str(clip), *options, "-"])


def verify(clip, geometry, fps, sound, length, motion=True):
    data = measure(clip)
    video = [s for s in data["streams"] if s["codec_type"] == "video"]
    audio = [s for s in data["streams"] if s["codec_type"] == "audio"]
    assert len(video) == 1 and len(audio) == int(any(sound)), data
    v = video[0]
    assert v["codec_name"] == "h264" and (v["width"], v["height"]) == geometry, v
    frames = int(v["nb_frames"])
    duration = float(v["duration"])
    assert abs(duration-length) < .45, (duration, length)
    assert fps*.90 <= frames/duration <= fps+.5, (frames, duration, fps)
    chunks = decode(clip, "-vf", "fps=5,scale=32:18", "-pix_fmt", "rgb24", "-f", "rawvideo")
    if motion:
        assert len({chunks[i:i+1728] for i in range(0, len(chunks), 1728)}) > 3, "Static output"
    skew_ms = None
    if audio:
        a = audio[0]
        assert a["codec_name"] == "aac" and int(a["sample_rate"]) == 48000
        skew_ms = round(1000*abs(float(v["start_time"])-float(a["start_time"])), 1)
        assert skew_ms < 150, (v, a)
        assert abs(float(a["duration"])-duration) < .20
        pcm = array.array("h", decode(clip, "-vn", "-f", "s16le", "-ar", "48000", "-ac", "1"))
        samples = pcm[-52000:-4000]
        for hz, expected in zip((440, 880), sound):
            power = abs(sum(x * complex(math.cos(i*hz*math.tau/48000), math.sin(i*hz*math.tau/48000))
                            for i, x in enumerate(samples))) / len(samples)
            assert (power > 200) == bool(expected), (clip, hz, power, expected)
    return dict(width=v["width"], height=v["height"], duration_s=duration,
                frames=frames, fps=round(frames/duration, 2), bytes=clip.stat().st_size,
                skew_ms=skew_ms)


def record(case, mode, fps, sound, seconds=3, width=1920, copy=False, hold=False, mb=0,
           bench=False, hotkey=True, expected=None):
    ui.modes[mode].set_active(True)
    ui.refresh()
    ui.hold.set_active(hold)
    ui.audio.set_active(sound[0])
    ui.mic.set_active(sound[1])
    ui.cursor.set_active(False)
    ui.auto.set_active(copy)
    ui.quality.set_active(ui.widths.index(width))
    ui.rate.set_active(ui.rates.index(fps))
    ui.cap.set_active(ui.caps.index(mb))
    old = ui.last
    wayland = not ui.direct()
    if not wayland and mode == 1:
        log("Sources", [s[0] for s in ui.sources])
        assert ui.sources, ui.status.get_text()
        ui.select_source(0)
    if mode == 2 and not wayland:
        # Keep the entire moving fixture inside the crop. A fixed desktop
        # quadrant can contain no animation, depending on WM placement.
        clients = x11_sources(ui.window, 1)
        assert clients, "Missing animation window"
        window = clients[0][2]
        left, top = window.get_origin()[-2:]
        w, h = window.get_width(), window.get_height()
        assert w >= 320 and h >= 180, (w, h)
        log("Cropping fixture", clients[0][0], left, top, w, h)
    if mode == 2 or wayland:
        ui.choose.clicked()
        if mode == 2:
            until(lambda: ui.picker is not None, 15, "No region chooser")
            wait(.2)
            bounds = ui.picker.bounds
            if wayland:
                ui.picker.press(None, type("Click", (), {"button": 1, "x": 0, "y": 0})())
                ui.picker.release(None, type("Click", (), {"button": 1, "x": bounds[0]/2,
                                                            "y": bounds[1]/2})())
            else:
                origin = ui.picker.area.get_window().get_origin()
                x, y = origin[-2:]
                sx, sy = [a / b for a, b in zip(bounds, ui.picker.original)]
                x1, y1 = x + round(left * sx), y + round(top * sy)
                x2, y2 = x + round((left+w) * sx), y + round((top+h) * sy)
                shortcut("mousemove", str(x2), str(y2), "mousedown", "1",
                         "mousemove", str(x1), str(y1), "mouseup", "1")
        until(lambda: ui.state == "ready", 15, "Source unavailable")
    wait(.15)
    start = time.monotonic()
    if hotkey:
        assert ui.global_key, ui.shortcuts.get_text()
        shortcut("keydown" if hold else "key", "ctrl+shift+r")
    else:
        ui.button.clicked()
    until(lambda: ui.state == "active", 15, "Recording did not start")
    ready = time.monotonic()
    partial = ui.file
    size = ui.size
    if mode == 2 and not wayland:
        assert abs(size[0]-w) <= 3 and abs(size[1]-h) <= 3, (size, w, h)
    if expected:
        assert size == expected, (size, expected)
    first = time.process_time()
    rss = []
    while time.monotonic()-ready < seconds:
        assert ui.state == "active", ui.status.get_text()
        rss.append(sum(int(Path(f"/proc/{pid}/statm").read_text().split()[1]) for pid in
                       (os.getpid(), os.getppid())) * os.sysconf("SC_PAGE_SIZE")/2**20)
        wait(.05)
    cpu = time.process_time()-first
    preset = ui.graph.writer.get_by_name("video_encoder").get_property("speed-preset").value_nick
    if case in ("display-1920-60", "baseline-1920-60"):
        assert preset == ("superfast" if case.startswith("display") else "veryfast"), preset
    rate = ui.graph.writer.get_by_name("rate")
    drops = rate.get_property("drop")
    duplicate = rate.get_property("duplicate")
    stop = time.monotonic()
    if hotkey:
        shortcut("keyup" if hold else "key", "ctrl+shift+r")
    else:
        ui.button.clicked()
    until(lambda: ui.state == "idle", 100, "File did not finalize")
    saved = time.monotonic()
    assert ui.last != old and ui.last.is_file() and not partial.exists(), ui.status.get_text()
    assert "unchanged" not in ui.status.get_text(), ui.status.get_text()
    if copy:
        cmd = (["wl-paste", "-n", "-t", "text/uri-list"] if wayland else
               ["xclip", "-selection", "clipboard", "-t", "text/uri-list", "-o"])
        assert subprocess.check_output(cmd, timeout=4).decode().strip() == ui.last.as_uri()
    original = partial.with_name(partial.name.replace(".partial", ""))
    stats = verify(original, size, fps, sound, stop-ready)
    if mb:
        assert ui.last.stat().st_size <= mb * 1_000_000
        assert ui.last != original and original.is_file(), (ui.last, original.stat().st_size)
        final = measure(ui.last)
        assert abs(float(final["format"]["duration"])-stats["duration_s"]) < .2
        decode(ui.last, "-f", "null")
        stats["share_bytes"] = ui.last.stat().st_size
    stats.update(case=case, preset=preset, target_fps=fps, start_ms=round(1000*(ready-start), 1),
                 save_ms=round(1000*(saved-stop), 1), cpu_one_core_pct=round(100*cpu/(stop-ready), 1),
                 peak_rss_mib=round(max(rss), 1), dropped=drops, duplicated=duplicate,
                 system=bool(sound[0]), microphone=bool(sound[1]), bench=bench)
    log("LINUX", json.dumps(stats))
    with OUTPUT.open("a", encoding="utf-8") as out:
        print(json.dumps(stats), file=out)
    return stats


def toolbar_snapshot(widget, filename):
    # GTK draws this widget tree only. There are no desktop pixels here.
    import cairo
    wait(.22)
    width, height = widget.get_allocated_width(), widget.get_allocated_height()
    log("Layout", filename, width, height)
    canvas = cairo.ImageSurface(cairo.FORMAT_ARGB32, width, height)
    widget.draw(cairo.Context(canvas))
    canvas.write_to_png(str(ROOT.parent / (filename + ".png")))
    return width, height


def exercise_toolbar():
    assert not ui.details.get_visible()
    width, height = toolbar_snapshot(ui.body, "linux")
    assert height <= 76 and width <= 720, (width, height)
    ui.mic.clicked()
    assert ui.mic.get_active()
    ui.audio.clicked()
    assert ui.audio.get_active()
    ui.body.get_style_context().add_class("dark")
    toolbar_snapshot(ui.body, "linux-dark")
    ui.audio.clicked()
    ui.mic.clicked()
    apply_palette(ui.body)
    ui.settings.clicked()
    wait(.3)
    assert ui.options_popover.get_visible()
    toolbar_snapshot(ui.options_popover, "linux-options")
    ui.settings.clicked()
    wait(.25)
    assert not ui.options_popover.get_visible()
    # A real click provides a GDK trigger event for the native source menu.
    x, y = ui.window.get_window().get_origin()[-2:]
    left, top = ui.choose.translate_coordinates(ui.window, 0, 0)
    shortcut("mousemove", str(x + left + 18), str(y + top + 16), "click", "1")
    wait(.16)
    assert ui.source_menu.get_visible()
    ui.source_menu.get_children()[0].activate()
    ui.source_menu.popdown()
    wait(.15)
    assert ui.source_index == 0
    return width, height


Gst.init(None)
OUTPUT.write_text("", encoding="utf-8")
ui = Desktop()
wait(.45)
log("Desktop", ui.shortcuts.get_text(), Gst.version_string())
assert not ui.audio.get_active() and not ui.mic.get_active()
if ui.direct():
    initial_size = exercise_toolbar()
    record("display", 0, 30, (False, False), copy=True)
    assert ui.review.get_visible() and ui.details.get_visible()
    w, h = toolbar_snapshot(ui.body, "linux-done")
    assert h > initial_size[1]
    ui.dismiss.clicked()
    wait(.3)
    assert not ui.details.get_visible()
    assert ui.body.get_allocated_height() == initial_size[1]
    record("window", 1, 60, (True, False), hold=True)
    record("region", 2, 30, (False, True), hotkey=False)
    record("both", 0, 30, (True, True), width=1280, copy=True, expected=(1280, 720))
    if os.environ.get("RUSTREEL_BENCH"):
        for iteration in range(3):
            for width, fps in [(1280, 30), (1920, 30)]:
                record(f"display-{width}-{fps}", 0, fps, (True, True), width=width,
                       seconds=5, bench=True, hotkey=False, expected=(width, width*9//16))
            # Compare on the same virtual desktop, with audio and alternating
            # order. Only this test process can override the live preset.
            standard_encoder = encoder
            for baseline in (iteration % 2 == 0, iteration % 2 != 0):
                try:
                    if baseline:
                        encoder = lambda w, h, b, f, **kw: standard_encoder(w, h, b, f)
                    record("baseline-1920-60" if baseline else "display-1920-60",
                           0, 60, (True, True), width=1920, seconds=5, bench=True,
                           hotkey=False, expected=(1920, 1080))
                finally:
                    encoder = standard_encoder
    if os.environ.get("RUSTREEL_SHARE_CHECK"):
        # Fill the screen with a hard-to-compress pattern. Only use the test display.
        noise = subprocess.Popen(["gst-launch-1.0", "-q", "videotestsrc", "is-live=true",
                                  "pattern=snow", "!", "video/x-raw,width=1920,height=1080,framerate=30/1",
                                  "!", "videoconvert", "!", "ximagesink"], stdout=subprocess.DEVNULL)
        try:
            wait(.6)
            record("share", 0, 30, (True, True), seconds=9, mb=5, copy=True)
        finally:
            noise.terminate()
            noise.wait(timeout=5)
else:
    record("portal", 0, 30, (False, False), hotkey=False)
    record("portal-region", 2, 30, (False, False), hotkey=False)
    if os.environ.get("RUSTREEL_BENCH"):
        for iteration in range(3):
            record("portal-display-30", 0, 30, (True, True), hotkey=False, bench=True,
                   expected=(1280, 720), copy=True)
            record("portal-region-60", 2, 60, (True, False), hotkey=False, bench=True,
                   expected=(640, 360))
if ui.xkey:
    ui.xkey.close()
ui.keys.close()
log("Desktop checks passed")
