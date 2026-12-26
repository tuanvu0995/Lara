#!/usr/bin/env python3
"""Puts together what Lara's first run on SenOS needs, on an x86-64 or ARM64 Linux without installing anything
(docs/browser.md, "First run on SenOS"). Every package is taken from Debian, checked against the checksum of its
index, and unpacked into a folder of its own.

    lara-engine.py toolchain <dir>          a compiler for ARM64 and glib-compile-schemas, of this system's release
    lara-engine.py engine <dir>             WPE WebKit and what it loads (Debian forky, ARM64): <dir>/root
    lara-engine.py sysroot <dir> <engine>   the engine's files with its headers, to link against: <dir>/root
    lara-engine.py tree <engine> <tools> <out>   the engine as files of a SenOS disk: no links, no documentation
    lara-engine.py check <tree>             every library that a program of the tree names is in the tree

Needs python3, ar and tar."""
import hashlib, lzma, os, re, shutil, struct, subprocess, sys, urllib.request

MIRROR = 'https://deb.debian.org/debian/'
ENGINE_SUITE = 'forky'

# What the engine needs beyond the libraries it links: GL, TLS, fonts, sound and video.
ENGINE = ['libwpewebkit-2.0-1', 'libc6', 'libegl1', 'libegl-mesa0', 'libgles2', 'libgl1-mesa-dri', 'glib-networking',
          'ca-certificates', 'fontconfig', 'fontconfig-config', 'fonts-dejavu-core', 'xkb-data',
          'gstreamer1.0-plugins-base', 'gstreamer1.0-plugins-good',
          # AV1 without FFmpeg (libgstdav1d and libdav1d)
          'gstreamer1.0-dav1d']
# Decoders and encoders of patented formats (H.264, H.265, AAC): the engine ships none (docs/browser.md, "Codecs").
# gstreamer1.0-libav and FFmpeg are not asked for; these would come along with libheif, which gdk-pixbuf brings.
PATENTED = {'libde265-0', 'libheif-plugin-libde265', 'libheif-plugin-ffmpegdec', 'libheif-plugin-x265',
            'libx264-165', 'libx265-224', 'gstreamer1.0-libav'}
# Headers and the files that the linker asks for, unpacked over the engine's libraries.
DEVELOPMENT = ['libc6-dev', 'linux-libc-dev', 'libcrypt-dev', 'libglib2.0-dev', 'libgio-2.0-dev', 'libsoup-3.0-dev',
               'libwpewebkit-2.0-dev', 'libwpe-1.0-dev', 'libxkbcommon-dev',
               # what Mesa is built against (tools/lara-mesa.sh)
               'libdrm-dev', 'libglvnd-dev', 'libglvnd-core-dev', 'zlib1g-dev', 'libexpat1-dev', 'libzstd-dev',
               'libvulkan-dev', 'libvulkan1',
               # the bring-up steps (tools/senos-steps)
               'libegl-dev', 'libgles-dev', 'libgl-dev']
# Packaging machinery and services: nothing that runs on SenOS loads them.
NEVER = {'debconf', 'dpkg', 'perl', 'perl-base', 'systemd', 'init-system-helpers', 'adduser', 'passwd',
         'sensible-utils', 'ucf', 'debianutils', 'bash', 'coreutils', 'dbus', 'dbus-user-session', 'dbus-daemon',
         'dbus-system-bus-common', 'dbus-session-bus-common', 'dbus-bin', 'python3', 'openssl-provider-legacy',
         'media-types', 'systemd-sysv', 'libpam-systemd', 'mount', 'util-linux'}


def index(suite, arch):
    """name -> fields, and virtual name -> packages that provide it."""
    release = urllib.request.urlopen(f'{MIRROR}dists/{suite}/Release').read().decode()
    path = f'main/binary-{arch}/Packages.xz'
    wanted = re.search(r'^ ([0-9a-f]{64})\s+\d+\s+' + re.escape(path) + '$', release, re.M).group(1)
    data = urllib.request.urlopen(f'{MIRROR}dists/{suite}/{path}').read()
    if hashlib.sha256(data).hexdigest() != wanted:
        sys.exit(f'the index of {suite} {arch} does not match its Release file')
    packages, provides = {}, {}
    for block in lzma.decompress(data).decode().split('\n\n'):
        fields = dict(line.split(': ', 1) for line in block.split('\n') if ': ' in line and not line.startswith(' '))
        if 'Package' in fields:
            packages[fields['Package']] = fields
            for item in fields.get('Provides', '').split(','):
                if item.strip():
                    provides.setdefault(item.split()[0], []).append(fields['Package'])
    return packages, provides


def closure(packages, provides, roots, skip):
    seen, todo = set(), list(roots)
    while todo:
        name = todo.pop()
        if name in seen or name in skip:
            continue
        seen.add(name)
        fields = packages[name]
        for group in (fields.get('Pre-Depends', '') + ',' + fields.get('Depends', '')).split(','):
            if group.strip():
                first = group.split('|')[0].split()[0].split(':')[0]
                if first not in packages:
                    first = provides.get(first, [None])[0]
                if first:
                    todo.append(first)
    return sorted(seen)


def unpack(packages, names, directory):
    debs, root = os.path.join(directory, 'debs'), os.path.join(directory, 'root')
    os.makedirs(debs, exist_ok=True)
    os.makedirs(root, exist_ok=True)
    for name in names:
        fields = packages[name]
        deb = os.path.join(debs, fields['Filename'].rsplit('/', 1)[1])
        if not os.path.exists(deb):
            data = urllib.request.urlopen(MIRROR + fields['Filename']).read()
            if hashlib.sha256(data).hexdigest() != fields['SHA256']:
                sys.exit(f'{name}: the checksum is wrong')
            with open(deb + '.part', 'wb') as file:
                file.write(data)
            os.rename(deb + '.part', deb)
        member = next(m for m in subprocess.check_output(['ar', 't', deb], text=True).split() if m.startswith('data.tar'))
        ar = subprocess.Popen(['ar', 'p', deb, member], stdout=subprocess.PIPE)
        subprocess.run(['tar', '-x', '--keep-directory-symlink', '-' + {'xz': 'J', 'zst': '-zstd', 'gz': 'z'}
                        [member.rsplit('.', 1)[1]], '-C', root], stdin=ar.stdout, check=True)
        if ar.wait():
            sys.exit(f'{name}: cannot read the package')
    with open(os.path.join(directory, 'packages.txt'), 'w') as file:
        file.writelines(f"{name} {packages[name]['Version']}\n" for name in names)
    print(f'{len(names)} packages in {root}')


def merged_usr(root):
    """Debian's /lib is a link to /usr/lib, which its libraries' linker scripts count on."""
    for name in ('lib', 'bin', 'sbin'):
        os.makedirs(os.path.join(root, 'usr', name), exist_ok=True)
        if not os.path.lexists(os.path.join(root, name)):
            os.symlink('usr/' + name, os.path.join(root, name))


def toolchain(directory):
    release = re.search(r'^VERSION_CODENAME=(\w+)', open('/etc/os-release').read(), re.M).group(1)
    arch = subprocess.check_output(['dpkg', '--print-architecture'], text=True).strip()
    here = set(subprocess.check_output(['dpkg-query', '-W', '-f', '${Package}\\n'], text=True).split())
    packages, provides = index(release, arch)
    roots = ['libglib2.0-bin']
    if arch != 'arm64':
        roots += ['gcc-aarch64-linux-gnu', 'g++-aarch64-linux-gnu', 'binutils-aarch64-linux-gnu']
    # what builds Mesa (tools/lara-mesa.sh)
    roots += ['meson', 'ninja-build', 'python3-mako', 'python3-yaml', 'python3-packaging', 'bison', 'flex', 'pkgconf']
    # Not the compiler's own C library and kernel headers: its linker would take them before the sysroot's.
    own = {'libc6-arm64-cross', 'libc6-dev-arm64-cross', 'linux-libc-dev-arm64-cross'}
    unpack(packages, closure(packages, provides, roots, here | NEVER | own), directory)


def engine(directory):
    packages, provides = index(ENGINE_SUITE, 'arm64')
    os.makedirs(os.path.join(directory, 'root'), exist_ok=True)
    merged_usr(os.path.join(directory, 'root'))
    unpack(packages, closure(packages, provides, ENGINE, NEVER | PATENTED), directory)


def sysroot(directory, engine_directory):
    root = os.path.join(directory, 'root')
    if not os.path.exists(root):
        os.makedirs(directory, exist_ok=True)
        subprocess.run(['cp', '-a', os.path.join(engine_directory, 'root'), root], check=True)
    merged_usr(root)
    packages, _ = index(ENGINE_SUITE, 'arm64')
    unpack(packages, DEVELOPMENT, directory)


LEFT_OUT = re.compile(r'^(usr/share/(doc|man|locale|lintian|bash-completion|info|gtk-doc|help|i18n|zoneinfo)|'
                      r'usr/include|usr/lib/aarch64-linux-gnu/(pkgconfig|cmake|gconv|caca)|usr/bin|usr/sbin|var|'
                      # a test browser that needs a window system of its own
                      r'usr/lib/aarch64-linux-gnu/wpe-webkit-2.0/MiniBrowser)(/|$)|'
                      # video decoding through VA-API: copies of the whole GL driver, and SenOS has no VA-API
                      r'usr/lib/aarch64-linux-gnu/dri/.*_drv_video\.so$')


def tree(engine_directory, tools_directory, out):
    root = os.path.realpath(os.path.join(engine_directory, 'root'))

    def inside(path):
        """The file that `path` of the root stands for, following links as they read inside the root."""
        for _ in range(40):
            if not os.path.islink(path):
                return path
            target = os.readlink(path)
            path = os.path.normpath(root + target if target.startswith('/') else
                                    os.path.join(os.path.dirname(path), target))
        return None

    files = {}  # path in the tree -> source
    for folder, folders, names in os.walk(root):
        for name in names + [d for d in folders if os.path.islink(os.path.join(folder, d))]:
            path = os.path.join(folder, name)
            relative = os.path.relpath(path, root)
            if relative in ('lib', 'bin', 'sbin') or LEFT_OUT.match(relative):
                continue
            source = inside(path)
            if not source or not os.path.exists(source):
                continue
            if os.path.isdir(source):
                for sub, _, inner in os.walk(source):
                    for item in inner:
                        real = inside(os.path.join(sub, item))
                        if real and os.path.isfile(real):
                            files[os.path.join(relative, os.path.relpath(os.path.join(sub, item), source))] = real
            else:
                files[relative] = source
    # A library once, under the name programs ask for (its soname), not under every name it has in Debian.
    names_of = {}
    for relative, source in files.items():
        if '.so' in relative:
            names_of.setdefault((os.path.dirname(relative), source), []).append(relative)
    for (folder, source), names in names_of.items():
        described = dynamic(source)
        soname = described and described[1] and os.path.join(folder, described[1])
        if soname in names:
            for name in names:
                if name != soname:
                    del files[name]
    # The loader is asked for by this path, and SenOS has no links.
    loader = 'usr/lib/ld-linux-aarch64.so.1'
    if loader in files:
        files['lib/ld-linux-aarch64.so.1'] = files.pop(loader)
    if os.path.exists(out):
        sys.exit(f'{out} exists already')
    for relative, source in files.items():
        target = os.path.join(out, relative)
        os.makedirs(os.path.dirname(target), exist_ok=True)
        shutil.copyfile(source, target)
        shutil.copymode(source, target)
    # What Debian makes when a package is installed, and unpacking does not.
    certificates = os.path.join(out, 'usr/share/ca-certificates')
    bundle = os.path.join(out, 'etc/ssl/certs/ca-certificates.crt')
    os.makedirs(os.path.dirname(bundle), exist_ok=True)
    with open(bundle, 'wb') as whole:
        for folder, _, names in sorted(os.walk(certificates)):
            for name in sorted(names):
                with open(os.path.join(folder, name), 'rb') as one:
                    whole.write(one.read().rstrip() + b'\n')
    tools = os.path.abspath(os.path.join(tools_directory, 'root'))
    # Debian keeps the program beside the library and puts a link with an absolute path in usr/bin.
    compile_schemas = next((os.path.join(folder, 'glib-compile-schemas') for folder, _, names in os.walk(tools)
                            if 'glib-compile-schemas' in names
                            and not os.path.islink(os.path.join(folder, 'glib-compile-schemas'))), None)
    schemas = os.path.join(out, 'usr/share/glib-2.0/schemas')
    if os.path.isdir(schemas):
        if not compile_schemas:
            sys.exit('no glib-compile-schemas among the tools: GLib programs end without the compiled schemas')
        libraries = ':'.join(os.path.join(tools, 'usr/lib', d) for d in os.listdir(os.path.join(tools, 'usr/lib')))
        subprocess.run([compile_schemas, schemas], env=dict(os.environ, LD_LIBRARY_PATH=libraries), check=True)
    for name in ('tmp', 'root'):
        os.makedirs(os.path.join(out, name), exist_ok=True)
    total = sum(os.path.getsize(os.path.join(f, n)) for f, _, names in os.walk(out) for n in names)
    print(f'{len(files)} files, {total >> 20} MiB in {out}')


def dynamic(path):
    """(the libraries an ARM64 ELF file names, its soname or None), or None for another file."""
    with open(path, 'rb') as file:
        data = file.read()
    if data[:6] != b'\x7fELF\x02\x01' or struct.unpack_from('<H', data, 18)[0] != 183:
        return None
    offset, = struct.unpack_from('<Q', data, 32)
    size, count = struct.unpack_from('<HH', data, 54)
    headers = [struct.unpack_from('<IIQQQQQQ', data, offset + i * size) for i in range(count)]
    loads = [h for h in headers if h[0] == 1]
    section = next((h for h in headers if h[0] == 2), None)
    if not section:
        return [], None
    entries = [struct.unpack_from('<QQ', data, at) for at in range(section[2], section[2] + section[5], 16)]
    table = next(value for tag, value in entries if tag == 5)  # DT_STRTAB, an address
    table = next(table - h[3] + h[2] for h in loads if h[3] <= table < h[3] + h[5])
    names, soname = [], None
    for tag, value in entries:
        if tag == 0:
            break
        if tag in (1, 14):  # DT_NEEDED, DT_SONAME
            name = data[table + value:data.index(b'\0', table + value)].decode()
            if tag == 1:
                names.append(name)
            else:
                soname = name
    return names, soname


def check(out):
    files, present = {}, set()
    for folder, _, names in os.walk(out):
        for name in names:
            present.add(name)
            described = dynamic(os.path.join(folder, name))
            if described is not None:
                files[os.path.relpath(os.path.join(folder, name), out)] = described[0]
    missing = sorted({(library, path) for path, wanted in files.items() for library in wanted if library not in present})
    for library, path in missing:
        print(f'missing {library}, named by {path}')
    print(f'{len(files)} ELF files, {len(missing)} missing names')
    if missing:
        sys.exit(1)


commands = {'toolchain': (toolchain, 1), 'engine': (engine, 1), 'sysroot': (sysroot, 2), 'tree': (tree, 3), 'check': (check, 1)}
if len(sys.argv) < 2 or sys.argv[1] not in commands or len(sys.argv) != 2 + commands[sys.argv[1]][1]:
    sys.exit(__doc__)
commands[sys.argv[1]][0](*sys.argv[2:])
