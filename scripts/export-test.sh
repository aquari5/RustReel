#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/local-env.sh
bash scripts/test.sh
bash scripts/smoke.sh
ffmpeg -v error -y -f lavfi -i testsrc2=size=1920x1080:rate=30 -f lavfi -i sine=frequency=600 -t 10 -c:v libx264 -preset ultrafast -crf 18 -c:a aac -movflags +faststart .local/tests/large.mp4
for sample in ruch large;do
    path=".local/tests/$sample"
    if [ -f "$path.share.mp4" ]; then mv "$path.share.mp4" "$path.previous.mp4";fi
    if [ "$sample" = "large" ];then RR_BIG=1 .local/rr-smoke --compress-test;else .local/rr-smoke --compress-test;fi
    ffmpeg -v error -xerror -i "$path.share.mp4" -fps_mode passthrough -enc_time_base demux -f null -
done
python3 scripts/check.py
python3 -B tests/mac_audio.py
