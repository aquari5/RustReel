"""Fast desktop contract tests. Real X11 and portal captures run separately."""
from pathlib import Path
import os
import sys
import shutil
import subprocess
import types
import unittest
from unittest.mock import Mock, patch

gi = types.ModuleType("gi")
gi.require_version = lambda *_: None
repo = types.ModuleType("gi.repository")
repo.Gtk, repo.Gdk, repo.Gio, repo.GLib, repo.Gst, repo.GdkPixbuf = [Mock() for _ in range(6)]
repo.GLib.Variant = lambda sig, data: (sig, data)
root = Path(__file__).resolve().parents[1]
adapter = {"__name__": "adapter"}
with patch.dict(sys.modules, {"gi": gi, "gi.repository": repo}), patch.object(sys, "argv", ["test", "/fake"]):
    for name in ("media", "shortcuts", "panel", "desktop"):
        file = root / "linux" / f"{name}.py"
        exec(compile(file.read_bytes(), str(file), "exec"), adapter)
Desktop, Portal = adapter["Desktop"], adapter["Portal"]


class TestAdapter(unittest.TestCase):
    def setUp(self):
        self.bus = Mock()
        self.bus.get_unique_name.return_value = ":1.19"
        self.fail = Mock()
        self.portal = Portal(self.bus, adapter["CAST"], self.fail)
        self.rust = Mock(return_value="/fake/RustReel.mp4")
        patcher = patch.dict(adapter, {"rust": self.rust})
        patcher.start()
        self.addCleanup(patcher.stop)

    def app(self, state="idle"):
        app = Desktop.__new__(Desktop)
        app.state = state
        app.portal = self.portal
        app.bus = self.bus
        app.quitting = app.pressed = app.held = False
        app.graph = app.timer = app.finalizer = app.poll = app.tray = None
        app.fd = app.last = app.picker = app.bar = app.xkey = None
        app.x11 = False
        app.mode = 0
        for field in ("status", "settings", "controls", "button", "window", "cursor", "review",
                      "auto", "quality", "rate", "cap", "hold", "capsule", "keys"):
            setattr(app, field, Mock())
        app.options = Mock(return_value=[1920,30,0,1,1,0,1])
        app.portal.failed = app.reset
        return app

    def request(self):
        ok = Mock()
        self.portal.create(ok, Mock())
        cb = self.bus.signal_subscribe.call_args.args[-1]
        path = self.portal.pending
        response = Mock()
        invoke = lambda: cb(None, None, path, None, None, response)
        return ok, response, invoke

    def test_clock_only_touches_disk_and_gtk_once_per_second(self):
        app = self.app("active")
        app.since, app.last_second = 100.0, None
        app.file, app.tray, app.bar, app.clock = Mock(), Mock(), Mock(), Mock()
        app.file.stat.return_value.st_size = 1_234_000
        with patch.object(adapter["time"], "monotonic", side_effect=[100.0, 100.24, 100.74, 101.02]):
            for _ in range(4):
                self.assertTrue(app.tick())
        for method in (app.file.stat, app.window.set_title, app.status.set_text,
                       app.tray.set_tooltip_text, app.clock.set_markup):
            self.assertEqual(method.call_count, 2)
        self.assertIn("00:01", app.status.set_text.call_args.args[0])
        app.state = "saving"
        self.assertFalse(app.tick())

    def test_window_loss_is_checked_between_clock_updates(self):
        app = self.app("active")
        app.mode, app.x11, app.portal_choice = 1, True, Mock()
        app.portal_choice.get_active.return_value = False
        app.client, app.toggle = Mock(), Mock()
        app.client.is_destroyed.return_value = True
        app.last_second = 0
        self.assertFalse(app.tick())
        app.toggle.assert_called_once()

    def test_denial_never_starts_another_source(self):
        ok, response, invoke = self.request()
        response.unpack.return_value = (2, {})
        invoke()
        self.fail.assert_called_once_with("The portal denied the request.")
        ok.assert_not_called()
        self.rust.assert_not_called()

    def test_cancel_stale_response(self):
        ok, response, invoke = self.request()
        self.portal.close()
        response.unpack.return_value = (0, {"session_handle": "/session"})
        invoke()
        ok.assert_not_called()
        self.assertIsNone(self.portal.session)
        self.bus.signal_unsubscribe.assert_called_once()

    def test_pick_only_requested_source(self):
        app = self.app("selecting")
        app.portal.session = "/test"
        app.mode = 1
        app.cursor.get_active.return_value = False
        self.bus.call_sync.return_value.unpack.return_value = (3,)
        app.created()
        args = self.bus.call_sync.call_args.args
        self.assertEqual(args[3], "SelectSources")
        opts = args[4][1][1]
        self.assertEqual(opts["types"], ("u", 2))
        self.assertEqual(opts["cursor_mode"], ("u", 1))
        self.assertEqual(opts["multiple"], ("b", False))

    def test_unsupported_portal(self):
        app = self.app("selecting")
        app.mode = 1
        self.bus.call_sync.return_value.unpack.return_value = (1,)
        with self.assertRaises(RuntimeError):
            app.created()

    def test_early_release_aborts_pending_start(self):
        app = self.app("selecting")
        app.pressed = app.held = True
        app.shortcut(False)
        self.assertEqual(app.state, "idle")
        self.rust.assert_called_once_with("ABORT")

    def test_repeat_key_ignored_and_release_stops_once(self):
        app = self.app("active")
        app.held = app.pressed = True
        app.graph = Mock()
        app.shortcut(True)
        app.shortcut(False)
        app.shortcut(False)
        app.graph.stop.assert_called_once()
        self.rust.assert_called_once_with("STOP")
        self.assertEqual(app.state, "saving")

    def test_error_keeps_partial(self):
        app = self.app("active")
        graph = app.graph = Mock()
        msg = types.SimpleNamespace(type=repo.Gst.MessageType.ERROR, parse_error=lambda: ("read error", "debug"))
        app.on_message(graph.bus, msg)
        graph.close.assert_called_once()
        self.assertEqual(app.state, "idle")
        self.rust.assert_called_once_with("ABORT")
        app.status.set_text.assert_called_with("read error")

    def test_close_when_busy(self):
        app = self.app("active")
        app.graph = Mock()
        app.close()
        self.assertTrue(app.quitting)
        self.assertEqual(app.state, "saving")
        app.timeout()
        self.assertEqual(app.state, "idle")
        repo.Gtk.main_quit.assert_called()

    def test_failed_export_never_touches_clipboard(self):
        app = self.app("saving")
        app.last = Path("/fake/original.mp4")
        app.has_audio = app.auto_copy = True
        app.size, app.fps, app.mb = (1920, 1080), 30, 5
        copy = Mock()
        with patch.dict(adapter, {"share_file": Mock(side_effect=RuntimeError("Too long")), "copy_clip": copy}):
            app.export()
        copy.assert_not_called()
        args = repo.GLib.idle_add.call_args.args
        self.assertEqual(args[1], app.last)
        self.assertIn("Clipboard unchanged", args[2])

    def test_coordinates_are_clipped_and_scaled(self):
        rect = adapter["clip_rect"]
        self.assertEqual(rect((900, 600), (-1, 25), (800, 450), (1600, 900)), (0, 50, 1600, 850))
        self.assertEqual(rect((8, 8), (8, 8), (10, 10), (200, 200)), (160, 160, 0, 0))

    def test_audio_off_never_probes_hardware(self):
        with patch("subprocess.check_output") as run:
            self.assertEqual(adapter["audio_devices"](False, False), [])
            run.assert_not_called()

    def test_default_monitor_is_not_a_microphone(self):
        with patch("shutil.which", return_value="pactl"), patch("subprocess.check_output",
                  side_effect=["1\tspeaker.monitor\ttest", "speaker.monitor"]):
            with self.assertRaises(RuntimeError):
                adapter["audio_devices"](False, True)

    def test_file_uri_is_escaped(self):
        with patch.dict(os.environ, {"DISPLAY": ":1", "WAYLAND_DISPLAY": ""}), \
                patch("shutil.which", return_value="xclip"), patch("subprocess.run") as run:
            run.return_value.returncode = 0
            self.assertTrue(adapter["copy_clip"](Path("/tmp/a b#1.mp4")))
            self.assertEqual(run.call_args.kwargs["input"], b"file:///tmp/a%20b%231.mp4\r\n")


if __name__ == "__main__":
    unittest.main()
