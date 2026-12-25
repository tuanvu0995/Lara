#!/bin/sh
# Builds the ladder programs and collects the file tree they need, on an ARM64 Linux with gcc, strace and the
# official Ladybird package (docs/browser.md). Usage: sh build.sh <output directory>. Run as a user that may
# use sudo (for chroot): every step is run inside the tree alone, so the tree is known to be complete.
set -eu
out=${1:?usage: build.sh <output directory>}
src=$(cd "$(dirname "$0")" && pwd)
tree=$out/tree
ladybird=/opt/ladybird
mkdir -p "$tree/ladder" "$out/expected" "$out/syscalls" "$tree/proc" "$tree/dev" "$tree/tmp" "$tree/etc"

for name in hello threads handover helper; do
    gcc -O2 -Wall -Wextra -pthread -o "$tree/ladder/$name" "$src/$name.c"
done
# The steps that need no dynamic linker, linked statically: they show what the kernel still lacks on its own.
for name in hello threads handover; do
    gcc -O2 -Wall -Wextra -pthread -static -o "$tree/ladder/$name-static" "$src/$name.c"
done

# A file at the path the programs ask for it; links are followed, as SenOS has none.
copy() {
    mkdir -p "$tree$(dirname "$1")"
    cp -L "$1" "$tree$1"
}
libraries() {
    ldd "$1" | awk '$2 == "=>" && $3 ~ /^\// { print $3 } $1 ~ /^\// { print $1 }'
}
programs="$tree/ladder/hello $tree/ladder/threads $tree/ladder/handover $tree/ladder/helper"
for helper in net image; do
    copy $ladybird/libexec/ladybird-$helper
    programs="$programs $ladybird/libexec/ladybird-$helper"
done
for program in $programs; do
    libraries "$program" | while read -r library; do copy "$library"; done
done
[ -d $ladybird/share ] && { mkdir -p "$tree$ladybird"; cp -rL $ladybird/share "$tree$ladybird/"; }

run() {     # name, program and arguments as seen inside the tree
    name=$1
    shift
    sudo mount --bind /proc "$tree/proc"
    status=0
    sudo chroot "$tree" "$@" >"$out/expected/$name.txt" 2>&1 || status=$?
    echo "exit status $status" >>"$out/expected/$name.txt"
    sudo strace -f -qq -o "$out/syscalls/$name.strace" chroot "$tree" "$@" >/dev/null 2>&1 || true
    sudo umount "$tree/proc"
    # From the program's own start on: what chroot did before is not its doing.
    awk '/execve\("\/(ladder|opt)/ { seen = 1 } seen' "$out/syscalls/$name.strace" |
        sed -E 's/^[0-9]+ +//; s/^<\.\.\. ([a-z0-9_]+) resumed.*/\1(/' | grep -oE '^[a-z0-9_]+\(' | tr -d '(' |
        sort -u >"$out/syscalls/$name.txt"
    rm "$out/syscalls/$name.strace"
}
run 1-hello /ladder/hello one
run 1s-hello-static /ladder/hello-static one
run 2s-threads-static /ladder/threads-static
run 3s-handover-static /ladder/handover-static
run 2-threads /ladder/threads
run 3-handover /ladder/handover
run 4a-image /ladder/helper $ladybird/libexec/ladybird-image --disable-sandbox
run 4b-net /ladder/helper $ladybird/libexec/ladybird-net --cache-path /tmp --http-disk-cache-mode disabled --disable-sandbox
(cd "$tree" && find . -type f | sort | xargs ls -l | awk '{ print $5, $9 }') >"$out/tree-files.txt"
