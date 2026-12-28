"""Measure the Linux video path on identical synthetic 1080p60 frames.

No display, audio device, or user files are used. Run with the test dependencies
in desktop.yml. CPU time covers GStreamer input, conversion, encoding and muxing.
"""
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "linux"))
from media import Gst, encoder

WIDTH, HEIGHT, FPS, FRAMES = 1920, 1080, 60, 120
BITRATE = WIDTH * HEIGHT * FPS // 10


def render_source(source):
    # A detailed stationary desktop with an animated inset. Then a full-frame
    # change of scene. Keep a single pre-rendered BGRx input for all trials.
    pattern = ("testsrc=size=1920x1080:rate=60:duration=1,"
               "drawgrid=width=50:height=30:thickness=1:color=gray@0.35[bg];"
               "testsrc2=size=704x396:rate=60:duration=1[small];"
               "[bg][small]overlay=320+120*t:240:shortest=1[desktop];"
               "testsrc2=size=1920x1080:rate=60:duration=1[motion];"
               "[desktop][motion]concat=n=2:v=1:a=0,format=bgra")
    subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", pattern,
                    "-frames:v", str(FRAMES), "-f", "rawvideo", str(source)],
                   check=True, timeout=60)
    assert source.stat().st_size == FRAMES * WIDTH * HEIGHT * 4


def run_pipeline(source, dest, chain):
    graph = ("filesrc name=source blocksize=8294400 ! "
             "rawvideoparse format=bgrx width=1920 height=1080 framerate=60/1 ! "
             + chain + "filesink name=dest sync=false")
    pipeline = Gst.parse_launch(graph)
    pipeline.get_by_name("source").set_property("location", str(source))
    pipeline.get_by_name("dest").set_property("location", str(dest))
    wall, cpu = time.monotonic(), time.process_time()
    try:
        if pipeline.set_state(Gst.State.PLAYING) == Gst.StateChangeReturn.FAILURE:
            raise RuntimeError("Encoder failed to start")
        msg = pipeline.get_bus().timed_pop_filtered(
            60 * Gst.SECOND, Gst.MessageType.ERROR | Gst.MessageType.EOS)
        if msg is None:
            raise TimeoutError("No end of stream")
        if msg.type == Gst.MessageType.ERROR:
            raise RuntimeError(msg.parse_error())
    finally:
        pipeline.set_state(Gst.State.NULL)
    return dict(cpu_ms=round(1000 * (time.process_time() - cpu) / FRAMES, 4),
                wall_ms=round(1000 * (time.monotonic() - wall) / FRAMES, 4))


def check_quality(reference, clip):
    probe = subprocess.check_output(
        ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
         "stream=codec_name,width,height,nb_frames,duration", "-of", "json", str(clip)],
        timeout=15)
    stream = json.loads(probe)["streams"][0]
    assert (stream["codec_name"], stream["width"], stream["height"],
            int(stream["nb_frames"])) == ("h264", WIDTH, HEIGHT, FRAMES)
    assert abs(float(stream["duration"]) - FRAMES / FPS) < 0.02
    out = subprocess.run(
        ["ffmpeg", "-hide_banner", "-nostats", "-xerror", "-i", str(clip),
         "-f", "rawvideo", "-pixel_format", "yuv420p", "-video_size", "1920x1080",
         "-framerate", str(FPS), "-i", str(reference), "-lavfi",
         "[0:v][1:v]ssim=stats_file=-", "-f", "null", "-"],
        check=True, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
    values = [float(s) for s in re.findall(r"All:([0-9.]+)", out.stdout)]
    assert len(values) == FRAMES, len(values)
    return dict(ssim=round(sum(values) / len(values), 6),
                desktop=round(sum(values[:FPS]) / FPS, 6),
                motion=round(sum(values[FPS:]) / FPS, 6))


def benchmark(folder):
    source, ref, clip = (folder / f for f in ("input.bgra", "reference.i420", "sample.mp4"))
    for w, h, fps, live, expected in (
            (1280, 720, 60, True, "veryfast"), (1920, 1080, 30, True, "veryfast"),
            (1920, 1080, 60, True, "superfast"), (1080, 1920, 60, True, "superfast"),
            (3840, 2160, 30, True, "superfast"), (1920, 1080, 60, False, "veryfast")):
        assert f"speed-preset={expected} " in encoder(w, h, BITRATE, fps, live=live)
    render_source(source)
    run_pipeline(source, ref, "videoconvert ! video/x-raw,format=I420 ! ")
    assert ref.stat().st_size == WIDTH * HEIGHT * FRAMES * 3 // 2
    base = encoder(WIDTH, HEIGHT, BITRATE, FPS) + "mp4mux name=mux ! "
    presets = ["veryfast", "superfast", "ultrafast"]
    # Rotate first and last position, including the first cold start.
    for index in range(len(presets)):
        for preset in presets[index:] + presets[:index]:
            chain, n = re.subn(r"speed-preset=\w+", f"speed-preset={preset}", base)
            assert n == 1
            timing = run_pipeline(source, clip, chain)
            result = dict(iteration=index + 1, preset=preset, bytes=clip.stat().st_size,
                          frames=FRAMES, **timing, **check_quality(ref, clip))
            print("ENCODER", json.dumps(result), flush=True)


if __name__ == "__main__":
    Gst.init(None)
    scratch = ROOT / ".local/tmp"
    scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=scratch) as dest:
        benchmark(Path(dest))
