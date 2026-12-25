#!/usr/bin/env python3
"""Boots SenOS in an emulated QEMU with a disk, signs in as root on the serial console and runs commands.
Usage: run.py <c3os.elf> <disk.img> <command>...   Env: TIMEOUT (seconds a command may take, default 300),
CORES (4), MEMORY (2G). A command "@sleep N" only waits."""
import os, subprocess, sys, threading, time

kernel, disk, commands = sys.argv[1], sys.argv[2], sys.argv[3:]
limit = float(os.environ.get('TIMEOUT', '300'))
qemu = subprocess.Popen(
    ['qemu-system-aarch64', '-M', 'virt,gic-version=2', '-cpu', 'cortex-a57', '-smp', os.environ.get('CORES', '4'),
     '-m', os.environ.get('MEMORY', '2G'), '-kernel', kernel, '-device', 'ramfb', '-device', 'virtio-keyboard-device',
     '-global', 'virtio-mmio.force-legacy=false', '-drive', f'file={disk},if=none,format=raw,id=hd0',
     '-device', 'virtio-blk-device,drive=hd0', '-device', 'virtio-rng-device', '-display', 'none', '-serial', 'stdio',
     '-monitor', 'none'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
out = bytearray()


def reader():
    while data := qemu.stdout.read1(4096):
        out.extend(data)


def wait(text, seconds, start=0):
    end = time.time() + seconds
    while time.time() < end and qemu.poll() is None:
        if text.encode() in out[start:]:
            return True
        time.sleep(0.05)
    return text.encode() in out[start:]


def send(line):
    qemu.stdin.write((line + '\r').encode())
    qemu.stdin.flush()


threading.Thread(target=reader, daemon=True).start()
try:
    if not wait('login:', 180):
        sys.exit('no login prompt:\n' + out[-3000:].decode(errors='replace'))
    wait('[gui]', 20)
    send('root')
    if not wait('root@c3os', 60):
        sys.exit('no shell:\n' + out[-2000:].decode(errors='replace'))
    time.sleep(1)
    for command in commands:
        start, began = len(out), time.time()
        send(command)
        done = wait('root@c3os:', limit, start + len(command))
        print(f'### {command}  ({time.time() - began:.1f} s{"" if done else ", NO PROMPT"})')
        print(out[start:].decode(errors='replace').replace('\r', ''))
        sys.stdout.flush()
finally:
    qemu.kill()
