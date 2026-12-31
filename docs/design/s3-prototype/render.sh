#!/bin/bash
# Renders the prototype's pictures under a broadway display, in the toolbox `cera`, into the folder given.
#   docs/design/s3-prototype/render.sh OUTDIR
set -eu
out=${1:?folder for the pictures}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out" ~/scratch/s3/target
cp "$here/../../../Cargo.lock" "$here/Cargo.lock" 2>/dev/null || true
toolbox run -c cera bash -c "
  set -e
  export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc CC_x86_64_unknown_linux_gnu=cc CXX_x86_64_unknown_linux_gnu=c++ AR_x86_64_unknown_linux_gnu=ar
  export CARGO_TARGET_DIR=$HOME/scratch/s3/target
  cd '$here' && cargo build -q --offline
  gtk4-broadwayd :177 >/dev/null 2>&1 & B=\$!
  sleep 1
  for shot in plain-off plain-on guided-off guided-on guided-one plain-one preview preview-call-out; do
    GDK_BACKEND=broadway BROADWAY_DISPLAY=:177 S3_PNG='$out'/s3-\$shot.png $HOME/scratch/s3/target/debug/s3-prototype \$shot
  done
  kill \$B
"
