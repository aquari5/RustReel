"""GStreamer capture and export. Embedded before desktop.py by the Rust launcher."""
from contextlib import nullcontext
import os
import shutil
import subprocess
import time
from pathlib import Path

import gi
gi.require_version("Gst", "1.0")
from gi.repository import Gst


def audio_devices(system, microphone):
    if not system and not microphone:
        return []
    if not shutil.which("pactl"):
        raise RuntimeError("Install pulseaudio-utils for audio recording.")

    def query(*args):
        return subprocess.check_output(
            ["pactl", *args], text=True, timeout=3, stderr=subprocess.DEVNULL).strip()

    available = {line.split("\t")[1] for line in query("list", "short", "sources").splitlines()
                 if "\t" in line}
    devices = []
    if system:
        monitor = query("get-default-sink") + ".monitor"
        if monitor not in available:
            raise RuntimeError("No monitor found for the default output.")
        devices.append(monitor)
    if microphone:
        mic = query("get-default-source")
        if mic not in available or mic.endswith(".monitor"):
            raise RuntimeError("Select an input device as your default microphone.")
        devices.append(mic)
    return devices


def encoder(w, h, bitrate, fps):
    return ("videoconvert ! videoscale add-borders=false ! "
            f"video/x-raw,format=I420,width={w},height={h},pixel-aspect-ratio=1/1 ! "
            f"x264enc tune=zerolatency speed-preset=veryfast bitrate={max(1, bitrate//1000)} "
            f"key-int-max={fps*2} ! h264parse ! queue ! mux.video_0 ")


def error_message(message):
    error, _ = message.parse_error()
    return str(error)


class CaptureGraph:
    """Probe the real negotiated pixels, including HiDPI PipeWire streams.
    No video reaches a file and no audio source opens during preview.
    """
    def __init__(self, source, properties, region, callback, fps=30):
        pipeline = Gst.Pipeline.new("capture")
        self.pipeline = pipeline
        self.bus = pipeline.get_bus()
        self.bus.add_signal_watch()
        self.handler = self.bus.connect("message", callback)
        self.feed = Gst.ElementFactory.make("tee")
        self.feed.set_property("allow-not-linked", True)
        self.source = Gst.ElementFactory.make(source)
        if not self.source:
            self.close()
            raise RuntimeError(f"Missing GStreamer source {source}.")
        try:
            for name, value in properties.items():
                self.source.set_property(name, value)
            self.probe = Gst.parse_bin_from_description(
                "queue max-size-buffers=1 leaky=downstream ! " +
                ("videoconvert ! video/x-raw,format=RGB ! " if region else "") +
                "fakesink name=preview sync=false async=false", True)
            for element in (self.source, self.feed, self.probe):
                pipeline.add(element)
            if source == "ximagesrc":
                caps = Gst.Caps.from_string(f"video/x-raw,framerate={fps}/1")
                linked = self.source.link_filtered(self.feed, caps)
            else:
                linked = self.source.link_filtered(self.feed, Gst.Caps.from_string("video/x-raw"))
            if not linked or not self.feed.link(self.probe):
                raise RuntimeError("Cannot connect the selected source.")
            if pipeline.set_state(Gst.State.PLAYING) == Gst.StateChangeReturn.FAILURE:
                raise RuntimeError("Could not start the preview.")
        except Exception:
            self.close()
            raise

    def snapshot(self):
        sample = self.probe.get_by_name("preview").get_property("last-sample")
        if sample is None:
            return None
        caps = sample.get_caps().get_structure(0)
        # gst-python 1.26 wraps borrowed structures in a context manager.
        with (caps if hasattr(caps, "__enter__") else nullcontext(caps)) as info:
            size = (info.get_int("width")[1], info.get_int("height")[1])
        if min(size) < 16:
            raise RuntimeError("Select a larger source.")
        self.size = size
        return sample

    def detach_preview(self):
        pad = self.probe.get_static_pad("sink").get_peer()
        self.feed.release_request_pad(pad)
        self.probe.set_state(Gst.State.NULL)
        self.pipeline.remove(self.probe)
        self.probe = None

    def record(self, path, rect, size, fps, devices):
        x, y, w, h = rect
        width, height = self.size
        if min(w, h) < 16 or min(x, y) < 0 or x+w > width or y+h > height:
            raise RuntimeError("The region no longer fits this source.")
        bitrate = min(42_000_000, max(2_000_000, size[0] * size[1] * fps // 10))
        graph = (
            "queue max-size-buffers=3 leaky=downstream ! "
            f"video/x-raw,width={width},height={height} ! "
            f"videocrop left={x} top={y} right={width-x-w} bottom={height-y-h} ! "
            f"videorate name=rate skip-to-first=true ! video/x-raw,framerate={fps}/1 ! " +
            encoder(*size, bitrate, fps) +
            "mp4mux name=mux ! filesink name=file sync=false ")
        if devices:
            graph += ("audiomixer name=mixer start-time-selection=first ! audioconvert ! "
                      "audioresample ! audio/x-raw,rate=48000,channels=2 ! "
                      "avenc_aac bitrate=128000 ! aacparse ! queue ! mux.audio_0 "
                      "audiotestsrc wave=silence is-live=true samplesperbuffer=480 ! "
                      "audio/x-raw,rate=48000,channels=2 ! mixer. ")
        for i in range(len(devices)):
            graph += (f"pulsesrc name=device{i} provide-clock=false buffer-time=80000 latency-time=10000 ! queue ! "
                      "audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=2 ! "
                      f"volume volume={1/len(devices)} ! mixer. ")
        self.writer = Gst.parse_bin_from_description(graph, True)
        for i, device in enumerate(devices):
            self.writer.get_by_name(f"device{i}").set_property("device", device)
        self.writer.get_by_name("file").set_property("location", str(path))
        self.pipeline.add(self.writer)
        if not self.feed.link(self.writer) or not self.writer.sync_state_with_parent():
            raise RuntimeError("Could not start the encoder.")

    def stop(self):
        if not self.pipeline.send_event(Gst.Event.new_eos()):
            raise RuntimeError("Could not finish the recording.")

    def close(self):
        self.bus.disconnect(self.handler)
        self.bus.remove_signal_watch()
        self.pipeline.set_state(Gst.State.NULL)


def transcode(original, pending, w, h, bitrate, fps, audio, duration_ms):
    graph = ("filesrc name=source ! qtdemux name=demux "
             "demux.video_0 ! queue ! h264parse ! avdec_h264 ! " +
             encoder(w, h, bitrate, fps) + "mp4mux name=mux ! filesink name=file ")
    if audio:
        # Keep the original AAC samples, avoiding another lossy encode.
        graph += "demux.audio_0 ! queue ! aacparse ! queue ! mux.audio_0 "
    pipeline = Gst.parse_launch(graph)
    try:
        pipeline.get_by_name("source").set_property("location", str(original))
        pipeline.get_by_name("file").set_property("location", str(pending))
        if pipeline.set_state(Gst.State.PLAYING) == Gst.StateChangeReturn.FAILURE:
            raise RuntimeError("Unable to start export.")
        msg = pipeline.get_bus().timed_pop_filtered(
            max(60, duration_ms // 100) * Gst.SECOND, Gst.MessageType.ERROR | Gst.MessageType.EOS)
        if msg is None:
            raise RuntimeError("Export timed out.")
        if msg.type == Gst.MessageType.ERROR:
            raise RuntimeError(error_message(msg))
    finally:
        pipeline.set_state(Gst.State.NULL)


def share_file(original, size, fps, mb, expected_audio, request):
    duration, audio = map(int, request("INFO").split())
    if bool(audio) != expected_audio:
        raise RuntimeError("Unexpected audio track count.")
    if not mb or original.stat().st_size <= mb * 1_000_000:
        return original
    for attempt in range(2):
        spec = request(f"PLAN {mb} {duration} {size[0]} {size[1]} {audio * 128000} {attempt}")
        if not spec:
            return original
        w, h, bitrate, pending = spec.split(" ", 3)
        transcode(original, pending, int(w), int(h), int(bitrate), fps, audio, duration)
        actual, sound = map(int, request("INFO").split())
        if audio != sound:
            raise RuntimeError("Audio lost during export.")
        result = request(f"PUBLISH {actual}")
        if result:
            return Path(result)
    raise RuntimeError("Cannot fit the selected size.")
