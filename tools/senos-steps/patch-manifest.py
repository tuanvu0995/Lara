#!/usr/bin/env python3
"""For a trial only: adds "All files" to what a built program asks for, so that it can read its libraries while
SenOS has no rule for them. Usage: patch-manifest.py <program>"""
import struct, sys

path = sys.argv[1]
data = bytearray(open(path, 'rb').read())
note = struct.pack('<III', 5, 16, 1) + b'c3os\0\0\0\0'
at = data.find(note)
if at < 0:
    sys.exit('no c3os note')
request = at + len(note) + 4
value, = struct.unpack_from('<I', data, request)
struct.pack_into('<I', data, request, value | 2)
open(path, 'wb').write(data)
print(f'request {value:#x} -> {value | 2:#x}')
