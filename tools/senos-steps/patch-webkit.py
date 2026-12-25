#!/usr/bin/env python3
"""For a throwaway trial only: makes a copy of libWPEWebKit that looks for its processes in another folder and under
names in lower case (SenOS takes no capital in a helper's name). Usage: patch-webkit.py <library> <copy> <folder>"""
import sys

library, copy, folder = sys.argv[1:]
data = open(library, 'rb').read()
changes = [(b'/usr/lib/aarch64-linux-gnu/wpe-webkit-2.0', folder.encode())]
changes += [(name, name.lower()) for name in (b'WPEWebProcess', b'WPENetworkProcess', b'WPEGPUProcess')]
for old, new in changes:
    if len(new) > len(old):
        sys.exit(f'{new!r} is longer than {old!r}')
    # only whole strings: between two zero bytes
    count = data.count(b'\0' + old + b'\0')
    data = data.replace(b'\0' + old + b'\0', b'\0' + new + b'\0' * (len(old) - len(new) + 1))
    print(f'{old.decode()}: {count} replaced')
open(copy, 'wb').write(data)
