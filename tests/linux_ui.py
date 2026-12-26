"""Contract tests for the GTK state machine using in-memory portal and media doubles."""
import runpy
import sys
import types
import unittest
from unittest.mock import Mock, patch
from pathlib import Path

gi = types.ModuleType("gi")
gi.require_version = lambda *_:None
repo = types.ModuleType("gi.repository")
repo.Gtk, repo.Gdk, repo.Gio, repo.GLib, repo.Gst = [Mock() for _ in range(5)]
repo.GLib.Variant = lambda sig, data: (sig, data)
with patch.dict(sys.modules, {"gi":gi, "gi.repository":repo}), patch.object(sys, "argv", ["test","/fake"]):
    adapter = runpy.run_path(str(Path(__file__).resolve().parents[1] / "linux/desktop.py"))
Desktop = adapter["Desktop"]


class TestUI(unittest.TestCase):
    def setUp(self):
        self.app = Desktop()
        self.app.bus.get_unique_name.return_value = ":1.19"
        self.rust=Mock(return_value="/fake/RustReel.mp4")
        self.patcher=patch.dict(Desktop.toggle.__globals__,{"rust":self.rust})
        self.patcher.start()
        self.addCleanup(self.patcher.stop)

    def test_select_cancel(self):
        self.app.toggle()
        self.assertEqual(self.app.state,"selecting")
        callback=self.app.bus.signal_subscribe.call_args.args[-1]
        params=Mock()
        params.unpack.return_value=(1,{})
        callback(None,None,None,None,None,params)
        self.assertEqual(self.app.state,"idle")
        self.rust.assert_called_once_with("ABORT")
        self.app.button.set_sensitive.assert_called_with(True)

    def test_no_duplicates(self):
        self.app.toggle()
        n=self.app.bus.call_sync.call_count
        self.app.toggle()
        self.assertEqual(self.app.bus.call_sync.call_count,n)

    def test_stop_and_finalize(self):
        self.app.state="active"
        self.app.pipeline=Mock()
        self.app.toggle()
        self.assertEqual(self.app.state,"saving")
        self.rust.assert_called_once_with("STOP")
        with patch("shutil.which",return_value=None):
            self.app.on_message(self.app.pipeline.get_bus(),types.SimpleNamespace(type=repo.Gst.MessageType.EOS))
        self.assertEqual(self.app.state,"idle")
        self.assertEqual([x.args[0] for x in self.rust.call_args_list],["STOP","FINISH","ABORT"])

    def test_error_keeps_partial(self):
        self.app.state="active"
        self.app.pipeline=Mock()
        msg=types.SimpleNamespace(type=repo.Gst.MessageType.ERROR,parse_error=lambda:("read error",None))
        self.app.on_message(self.app.pipeline.get_bus(),msg)
        self.assertEqual(self.app.state,"idle")
        self.rust.assert_called_once_with("ABORT")
        self.app.status.set_text.assert_called_with("read error")

    def test_close_when_busy(self):
        self.app.state="active"
        self.app.pipeline=Mock()
        self.app.close()
        self.assertTrue(self.app.quitting)
        self.assertEqual(self.app.state,"saving")
        self.app.on_timeout()
        self.assertEqual(self.app.state,"idle")
        repo.Gtk.main_quit.assert_called()

if __name__ == '__main__':
    unittest.main()
