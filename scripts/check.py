"""Inspect generated test files only. No desktop data or user recordings."""
import json
from pathlib import Path
import subprocess


def probe(path):
    return json.loads(subprocess.check_output(
        ['ffprobe','-v','error','-show_packets','-show_entries',
         'packet=stream_index,dts:stream=codec_name,width,height,nb_frames,duration:format=size,duration',
         '-of','json',path]))


def verify(path):
    content=probe(path)
    last={}
    for packet in content['packets']:
        time=packet.get('dts')
        track=packet['stream_index']
        assert time is not None and (track not in last or time>last[track]), packet
        last[track]=time
    print(path,content['format'],content['streams'])
    assert len(last)==len(content['streams'])
    return content


for fps in (30,60):
    path=Path(next(line[5:] for line in Path(f'.local/smoke-{fps}.log').read_text().splitlines() if line.startswith('FILE ')))
    video=verify(path)['streams'][0]
    assert video['codec_name']=='h264' and int(video['nb_frames'])>20 and float(video['duration'])>=2
for name,cap in [('ruch',440000),('large',5_000_000)]:
    path=Path(f'.local/tests/{name}.mp4')
    initial=probe(path)
    result=verify(path.with_suffix('.share.mp4'))
    assert int(result['format']['size'])<=cap<int(initial['format']['size'])
    assert abs(float(initial['format']['duration'])-float(result['format']['duration']))<0.15
    assert {t['codec_name'] for t in result['streams']}=={'h264','aac'}
    assert next(t['nb_frames'] for t in initial['streams'] if t['codec_name']=='h264')==next(t['nb_frames'] for t in result['streams'] if t['codec_name']=='h264')
    print("bytes",initial['format']['size'],'->',result['format']['size'],'cap',cap)
