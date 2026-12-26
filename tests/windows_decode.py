"""Independent decode of the synthetic Windows clips. No media leaves the runner."""
from pathlib import Path
import math
import subprocess
import array
import imageio_ffmpeg

FFMPEG = imageio_ffmpeg.get_ffmpeg_exe()


def decode(path, *args):
    return subprocess.check_output([FFMPEG, "-hide_banner", "-loglevel", "error", "-xerror",
                                    "-i", str(path), *args, "-"])


def check(path, audio):
    # Decode the entire video before sampling its orientation.
    decode(path, "-f", "null")
    data = decode(path, "-vf", "scale=32:18", "-frames:v", "1",
                  "-f", "rawvideo", "-pix_fmt", "rgb24")
    assert len(data) == 32 * 18 * 3
    r, g, b = data[:3]
    btm = list(data[-3:])
    print(path.name, "top", [r, g, b], "bottom", btm)
    assert r > 165 and b < 90 and btm[2] > 165 and btm[0] < 90
    if audio:
        pcm = array.array("h", decode(path, "-vn", "-f", "s16le", "-ar", "48000", "-ac", "2"))
        assert abs(len(pcm)/96000 - 5) < 0.15
        for channel, freq in enumerate((440, 880)):
            samples = pcm[24000+channel:120000:2]
            power = lambda hz: abs(sum(x * complex(math.cos(i*hz*math.tau/48000),
                                math.sin(i*hz*math.tau/48000)) for i, x in enumerate(samples))) / len(samples)
            assert power(freq) > 500 and power(freq) > 3 * power(1500)


if __name__ == "__main__":
    root = Path(__file__).resolve().parents[1] / ".local/desktop-tests"
    check(root / "native-360.mp4", False)
    check(root / "native-1080.mp4", True)
    check(root / "native-1080.share.mp4", True)
    for name in ("window", "region"):
        clip = root / (name + ".mp4")
        check(clip, False)
        data = decode(clip, "-vf", "fps=4,scale=32:18", "-f", "rawvideo", "-pix_fmt", "rgb24")
        frames = [data[i:i+1728] for i in range(0, len(data), 1728)]
        assert len(frames) >= 15
        assert len({frame[864:960] for frame in frames}) > 4, "Expected moving test content"
