#!/bin/sh
# Makes the test videos from nothing but these formulas (ffmpeg with libx264, libvpx and libopus).
# Two seconds of 40 pictures, each a plain grey one step lighter than the last, so that a picture
# tells its time; a tone that starts at one second tells the sound's (`silent.mp4`
# has none, for tests that would play it).
set -eu
cd "$(dirname "$0")"
picture="nullsrc=s=64x48:r=20:d=2,geq=lum='40+4*N':cb=128:cr=128,format=yuv420p"
tone="aevalsrc='if(gte(t,1),0.5*sin(2*PI*440*t),0)':s=48000:d=2"
exact="-fflags +bitexact -flags:v +bitexact -flags:a +bitexact -map_metadata -1"
# shellcheck disable=SC2086
{
    ffmpeg -v error -y -f lavfi -i "$picture" -f lavfi -i "$tone" -c:v libx264 -profile:v high -bf 2 -g 10 -c:a aac -b:a 48k $exact grey.mp4
    ffmpeg -v error -y -f lavfi -i "$picture" -f lavfi -i "$tone" -c:v libvpx-vp9 -g 10 -b:v 60k -c:a libopus -b:a 24k $exact grey.webm
    ffmpeg -v error -y -f lavfi -i "$picture" -c:v libx264 -profile:v high -bf 2 -g 10 $exact silent.mp4
}
