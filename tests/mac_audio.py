"""Verify audio preservation on synthetic size-limited macOS exports."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
TEST = ROOT / ".local/rr-smoke"
VIDEO = ROOT / ".local/tests/large.mp4"


def ffmpeg(*args):
    return subprocess.check_output(["ffmpeg", "-nostdin", "-v", "error", "-xerror", *args],
                                   timeout=60)


def streams(path):
    data = subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_entries",
         "stream=codec_name,codec_type,start_time,duration,nb_frames",
         "-of", "json", path], timeout=15)
    return json.loads(data)["streams"]


def packets(path, track):
    return ffmpeg("-i", path, "-map", f"0:a:{track}", "-c:a", "copy",
                  "-f", "hash", "-hash", "sha256", "-")


def check(name, audio, expected):
    with tempfile.TemporaryDirectory(dir=ROOT / ".local/tmp") as tmp:
        folder = Path(tmp) / ".local/tests"
        folder.mkdir(parents=True)
        source = folder / "large.mp4"
        clip = folder / "large.share.mp4"
        ffmpeg("-i", VIDEO, *audio, "-t", "10", "-c:v", "copy", source)
        subprocess.run([TEST, "--compress-test"], cwd=tmp, check=True, timeout=30,
                       env=dict(os.environ, RR_BIG="1"))
        assert clip.stat().st_size <= 5_000_000 < source.stat().st_size
        before, after = streams(source), streams(clip)
        assert len(before) == len(after) == len(expected) + 1
        assert before[0]["nb_frames"] == after[0]["nb_frames"]
        for a, b in zip(before, after):
            assert a["codec_name"] == b["codec_name"]
            for key in ("start_time", "duration"):
                assert abs(float(a[key]) - float(b[key])) < .055, (name, key, a, b)
        for i, unchanged in enumerate(expected):
            assert (packets(source, i) == packets(clip, i)) == unchanged, (name, i)
        ffmpeg("-i", clip, "-map", "0", "-f", "null", "-")
        print("Verified", name)


if __name__ == "__main__":
    check("silent", ["-an"], [])
    check("stereo", ["-map", "0", "-c:a", "aac", "-b:a", "112k",
                     "-ar", "48000", "-ac", "2"], [True])
    check("two tracks", ["-f", "lavfi", "-i", "sine=frequency=890:sample_rate=48000",
                         "-map", "0", "-map", "1:a", "-c:a:0", "copy",
                         "-c:a:1", "aac", "-b:a:1", "80k"], [True, True])
    check("delayed", ["-itsoffset", "0.375", "-i", VIDEO, "-map", "0:v",
                      "-map", "1:a", "-c:a", "copy"], [True])
    check("over budget", ["-f", "lavfi", "-i", "anoisesrc=seed=11:r=48000",
                          "-map", "0:v", "-map", "1:a", "-ac", "2",
                          "-c:a", "aac", "-b:a", "256k"], [False])
