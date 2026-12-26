#!/usr/bin/env python3
"""Boots SenOS in an emulated QEMU with a disk, signs in as root on the serial console and runs commands.
Usage: run.py <c3os.elf> <disk.img> <command>...   Env: TIMEOUT (seconds a command may take, default 300),
CORES (4), MEMORY (2G), HVF=1 (the Mac's own cores), NET=1 (a network card on QEMU's user network),
X86=1 (an amd64 kernel, c3os.bin, on a q35 PC; KVM=1 with the host's cores). Not sent to the shell: "@sleep N" waits,
"@shot FILE" writes the screen as a PNG, "@type TEXT" types on the keyboard and presses Return."""
import os, socket, subprocess, sys, tempfile, threading, time

kernel, disk, commands = sys.argv[1], sys.argv[2], sys.argv[3:]
limit = float(os.environ.get('TIMEOUT', '300'))
monitor_path = tempfile.mktemp()
if os.environ.get('X86'):
    pc = os.environ.get('KVM')
    command = ['qemu-system-x86_64', '-M', 'q35' + (',accel=kvm' if pc else ''), '-cpu', 'host' if pc else 'max',
               '-vga', 'none', '-device', 'virtio-keyboard-pci', '-device', 'virtio-blk-pci,drive=hd0',
               '-device', 'virtio-rng-pci']
    network = ['-netdev', 'user,id=n0', '-device', 'virtio-net-pci,netdev=n0']
else:
    command = ['qemu-system-aarch64'] + (['-M', 'virt,gic-version=3,highmem-ecam=off', '-accel', 'hvf', '-cpu', 'host']
               if os.environ.get('HVF') else ['-M', 'virt,gic-version=2', '-cpu', 'cortex-a57']) + \
              ['-device', 'virtio-keyboard-device', '-global', 'virtio-mmio.force-legacy=false',
               '-device', 'virtio-blk-device,drive=hd0', '-device', 'virtio-rng-device']
    network = ['-netdev', 'user,id=n0', '-device', 'virtio-net-device,netdev=n0']
qemu = subprocess.Popen(
    command + ['-smp', os.environ.get('CORES', '4'), '-m', os.environ.get('MEMORY', '2G'), '-kernel', kernel,
               '-device', 'ramfb', '-drive', f'file={disk},if=none,format=raw,id=hd0', '-display', 'none',
               '-serial', 'stdio', '-monitor', f'unix:{monitor_path},server,nowait']
    + (network if os.environ.get('NET') else []),
    stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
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


def monitor(command):
    """One command of QEMU's monitor."""
    with socket.socket(socket.AF_UNIX) as connection:
        connection.connect(monitor_path)
        connection.sendall((command + '\n').encode())
        time.sleep(0.3)


def type_text(text):
    names = {' ': 'spc', '/': 'slash', '.': 'dot', '-': 'minus', '_': 'shift-minus', ':': 'shift-semicolon', '=': 'equal',
             '&': 'shift-7'}
    for c in text:
        monitor('sendkey ' + names.get(c, 'shift-' + c.lower() if c.isupper() else c))
    monitor('sendkey ret')


def send(line):
    qemu.stdin.write((line + '\r').encode())
    qemu.stdin.flush()


threading.Thread(target=reader, daemon=True).start()
try:
    if not wait('login:', 180):
        sys.exit('no login prompt:\n' + out[-3000:].decode(errors='replace'))
    wait('[gui]', 20)
    send('root')
    if not wait('root@', 60):
        sys.exit('no shell:\n' + out[-2000:].decode(errors='replace'))
    time.sleep(1)
    for command in commands:
        word, _, rest = command.partition(' ')
        if word.startswith('@'):
            if word == '@sleep':
                time.sleep(float(rest))
            elif word == '@shot':
                monitor(f'screendump {os.path.abspath(rest)} -f png')
                time.sleep(2)
            elif word == '@type':
                type_text(rest)
            print(f'### {command}')
            continue
        start, began = len(out), time.time()
        send(command)
        done = wait(':~# ', limit, start + len(command))
        print(f'### {command}  ({time.time() - began:.1f} s{"" if done else ", NO PROMPT"})')
        print(out[start:].decode(errors='replace').replace('\r', ''))
        sys.stdout.flush()
finally:
    qemu.kill()
