#!/usr/bin/env python3
"""Puts together what Lara's first run on SenOS needs, on an x86-64 or ARM64 Linux without installing anything
(docs/browser.md, "First run on SenOS"). Every package is taken from Debian, checked against the checksum of its
index, and unpacked into a folder of its own.

    lara-engine.py toolchain <dir>          a compiler for ARM64 and glib-compile-schemas, of this system's release
    lara-engine.py engine <dir> [arm64|amd64] [<webkit>] [<mesa>]
                                            WPE WebKit and what it loads (Debian forky): <dir>/root; with <webkit>,
                                            the install folder of tools/lara-webkit.sh in place of Debian's WebKit;
                                            with <mesa>, that of tools/lara-mesa.sh in place of Debian's Mesa
    lara-engine.py sysroot <dir> <engine>   the engine's files with its headers, to link against: <dir>/root
    lara-engine.py tree <engine> <tools> <out>   the engine as files of a SenOS disk: no links, no documentation
    lara-engine.py library <tree> <out>     a tree as MeoOS's library package `webkit` (/data/apps/webkit): lib/,
                                            libexec/, share/, etc/; every program names the loader in lib/
    lara-engine.py check <tree>             every library that a program of the tree names is in the tree

Needs python3, ar and tar; `library` also patchelf."""
import hashlib, lzma, os, re, shutil, struct, subprocess, sys, urllib.request

MIRROR = 'https://deb.debian.org/debian/'
ENGINE_SUITE = 'forky'

# Debian's architecture -> (directory of libraries, ELF machine, where the loader is asked for)
ARCHES = {'arm64': ('aarch64-linux-gnu', 183, 'lib/ld-linux-aarch64.so.1'),
          'amd64': ('x86_64-linux-gnu', 62, 'lib64/ld-linux-x86-64.so.2')}
# Our own WebKit (tools/lara-webkit.sh) wants WebRTC through GStreamer, which Debian's build leaves out.
OWN_WEBKIT = ['libgstreamer-plugins-bad1.0-0', 'gstreamer1.0-nice']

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
    for name in ('lib', 'lib64', 'bin', 'sbin'):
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


# Debian's Mesa, which brings LLVM (and z3): with our own (tools/lara-mesa.sh) none of them comes along.
DEBIAN_MESA = {'libegl-mesa0', 'libgl1-mesa-dri', 'libgbm1', 'mesa-libgallium', 'libglx-mesa0'}


def engine(directory, arch='arm64', webkit=None, mesa=None):
    if arch not in ARCHES:
        sys.exit(f'{arch}: not one of {", ".join(ARCHES)}')
    packages, provides = index(ENGINE_SUITE, arch)
    root = os.path.join(directory, 'root')
    os.makedirs(root, exist_ok=True)
    merged_usr(root)
    roots = [name for name in ENGINE if not (mesa and name in DEBIAN_MESA)] + (OWN_WEBKIT if webkit else [])
    names = closure(packages, provides, roots, NEVER | PATENTED | (DEBIAN_MESA if mesa else set()))
    if webkit:
        # what Debian's WebKit loads stays; its own files give way to ours
        names.remove('libwpewebkit-2.0-1')
    unpack(packages, names, directory)
    if webkit:
        subprocess.run(['cp', '-R', os.path.join(webkit, '.') , root], check=True)
    if mesa:
        subprocess.run(['cp', '-R', os.path.join(mesa, '.'), root], check=True)
    with open(os.path.join(directory, 'arch.txt'), 'w') as file:
        file.write(arch + '\n')


def arch_of(engine_directory):
    try:
        return open(os.path.join(engine_directory, 'arch.txt')).read().strip()
    except FileNotFoundError:
        return 'arm64'


def sysroot(directory, engine_directory):
    root = os.path.join(directory, 'root')
    if not os.path.exists(root):
        os.makedirs(directory, exist_ok=True)
        subprocess.run(['cp', '-a', os.path.join(engine_directory, 'root'), root], check=True)
    merged_usr(root)
    packages, _ = index(ENGINE_SUITE, arch_of(engine_directory))
    unpack(packages, DEVELOPMENT, directory)


LEFT_OUT = re.compile(r'^(usr/share/(doc|man|locale|lintian|bash-completion|info|gtk-doc|help|i18n|zoneinfo)|'
                      r'usr/include|usr/lib/[^/]+-linux-gnu/(pkgconfig|cmake|gconv|caca)|usr/bin|usr/sbin|var|'
                      # a test browser that needs a window system of its own
                      r'usr/lib/[^/]+-linux-gnu/wpe-webkit-2.0/MiniBrowser)(/|$)|'
                      # video decoding through VA-API: copies of the whole GL driver, and SenOS has no VA-API
                      r'usr/lib/[^/]+-linux-gnu/dri/.*_drv_video\.so$')

# Of a package's folder of documentation, only its `copyright` is kept.
DOC_FOLDER = re.compile(r'^usr/share/doc/[^/]+$')
COPYRIGHT = re.compile(r'^usr/share/doc/[^/]+/copyright$')

def tree(engine_directory, tools_directory, out):
    root = os.path.realpath(os.path.join(engine_directory, 'root'))
    loader = ARCHES[arch_of(engine_directory)][2]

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
            if relative in ('lib', 'lib64', 'bin', 'sbin'):
                continue
            # Of the documentation, each package's copyright notices alone: they go wherever its files go. A
            # package's folder there is sometimes a link to another package's.
            if DOC_FOLDER.match(relative):
                notice = inside(os.path.join(inside(path) or path, 'copyright'))
                if os.path.islink(path) and notice and os.path.isfile(notice):
                    files[os.path.join(relative, 'copyright')] = notice
                continue
            if COPYRIGHT.match(relative):
                source = inside(path)
                if source and os.path.isfile(source):
                    files[relative] = source
                continue
            if LEFT_OUT.match(relative):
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
    if 'usr/' + loader in files:
        files[loader] = files.pop('usr/' + loader)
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
                            and not os.path.islink(os.path.join(folder, 'glib-compile-schemas'))),
                           shutil.which('glib-compile-schemas'))
    schemas = os.path.join(out, 'usr/share/glib-2.0/schemas')
    if os.path.isdir(schemas):
        if not compile_schemas:
            sys.exit('no glib-compile-schemas among the tools: GLib programs end without the compiled schemas')
        lib = os.path.join(tools, 'usr/lib')
        libraries = ':'.join(os.path.join(lib, d) for d in os.listdir(lib)) if os.path.isdir(lib) else ''
        subprocess.run([compile_schemas, schemas], env=dict(os.environ, LD_LIBRARY_PATH=libraries), check=True)
    write_mime_globs(os.path.join(out, 'usr/share/mime'))
    for name in ('tmp', 'root'):
        os.makedirs(os.path.join(out, name), exist_ok=True)
    total = sum(os.path.getsize(os.path.join(f, n)) for f, _, names in os.walk(out) for n in names)
    print(f'{len(files)} files, {total >> 20} MiB in {out}')


def write_mime_globs(mime):
    """Writes mime/globs2 from mime/packages, what update-mime-database would make (the Mac has none). Without it
    WebKit knows no type for a file name: the video controls' icons stay empty."""
    import xml.etree.ElementTree as tree
    packages = os.path.join(mime, 'packages')
    if not os.path.isdir(packages):
        return
    space = '{http://www.freedesktop.org/standards/shared-mime-info}'
    lines = set()
    for name in sorted(os.listdir(packages)):
        if name.endswith('.xml'):
            for kind in tree.parse(os.path.join(packages, name)).getroot().iter(space + 'mime-type'):
                for glob in kind.iter(space + 'glob'):
                    lines.add((int(glob.get('weight', '50')), kind.get('type'), glob.get('pattern')))
    with open(os.path.join(mime, 'globs2'), 'w') as out:
        out.write('# generated by tools/lara-engine.py from mime/packages\n')
        for weight, kind, pattern in sorted(lines, key=lambda line: (-line[0], line[1], line[2])):
            out.write(f'{weight}:{kind}:{pattern}\n')


# The library package that MeoOS installs in /data/apps/webkit (its docs/packages.md, "Dependencies: shared
# libraries"): an app that depends on it reads these files and starts libexec/ under its own identity.
LIBRARY = '/data/apps/webkit'
# Of a tree's usr/share: what nothing on MeoOS reads, and a copy of xkeyboard-config-2 under X11/xkb.
# The names a MeoOS package holds (its tools/c3pkg.py, path_ok)
PACKAGE_PATH = re.compile(r'([A-Za-z0-9_+-][A-Za-z0-9._+-]*)(/[A-Za-z0-9_+-][A-Za-z0-9._+-]*)*')
SHARE_LEFT_OUT = {'bug', 'gcc', 'perl5', 'X11', 'libwacom', 'libinput', 'dictionaries-common', 'lintian'}


def interpreter(path):
    """The loader that an ELF file names (PT_INTERP), or None."""
    with open(path, 'rb') as file:
        data = file.read(65536)
    if data[:6] != b'\x7fELF\x02\x01':
        return None
    offset, = struct.unpack_from('<Q', data, 32)
    size, count = struct.unpack_from('<HH', data, 54)
    for i in range(count):
        kind, _, at, _, _, length = struct.unpack_from('<IIQQQQ', data, offset + i * size)
        if kind == 3:
            with open(path, 'rb') as file:
                file.seek(at)
                return file.read(length).rstrip(b'\0').decode()
    return None


def library(tree_directory, out):
    """tree_directory: the output of `tree` with our WebKit (its files at data/apps/webkit/)."""
    if os.path.exists(out):
        sys.exit(f'{out} exists already')
    own = os.path.join(tree_directory, LIBRARY.lstrip('/'))
    if not os.path.isdir(os.path.join(own, 'libexec')):
        sys.exit(f'{tree_directory}: no {LIBRARY}/libexec, not a tree of our own WebKit (tools/lara-webkit.sh)')
    moves = []  # (source, path in the package)
    for folder, _, names in os.walk(tree_directory):
        for name in names:
            source = os.path.join(folder, name)
            relative = os.path.relpath(source, tree_directory)
            parts = relative.split('/')
            if relative.startswith(LIBRARY.lstrip('/') + '/'):
                target = os.path.relpath(source, own)
            elif parts[0] in ('lib', 'lib64') and name.startswith('ld-linux'):
                target = 'lib/' + name
            elif parts[:2] == ['usr', 'lib'] and len(parts) > 3 and parts[2].endswith('-linux-gnu'):
                target = '/'.join(['lib'] + parts[3:])
            elif parts[:2] == ['usr', 'share'] and len(parts) > 3 and parts[2] not in SHARE_LEFT_OUT:
                target = '/'.join(['share'] + parts[2:])
            elif parts[:2] == ['etc', 'fonts'] or relative == 'etc/ssl/certs/ca-certificates.crt':
                target = relative
            else:
                continue  # programs and data of Debian's services, /etc of the build, usr/lib outside the triplet
            if not PACKAGE_PATH.fullmatch(target) or len(target) > 100 or target.count('/') > 8:
                print(f'left out, a path MeoOS packages do not take (characters, 100 bytes, 8 folders): {target}')
                continue
            moves.append((source, target))
    loader = next(t for _, t in moves if t.startswith('lib/ld-linux'))
    for source, target in moves:
        path = os.path.join(out, target)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        shutil.copyfile(source, path)
        shutil.copymode(source, path)
        # paths that Debian's packages wrote into their configuration and caches
        if target.startswith('etc/fonts/') or target.endswith(('loaders.cache', '.json')):
            text = open(path, 'rb').read()
            for old, new in ((b'/usr/share/', LIBRARY.encode() + b'/share/'), (b'/etc/fonts', LIBRARY.encode() + b'/etc/fonts'),
                             (re.compile(rb'/usr/lib/[a-z0-9_]+-linux-gnu/'), LIBRARY.encode() + b'/lib/')):
                text = old.sub(new, text) if hasattr(old, 'sub') else text.replace(old, new)
            open(path, 'wb').write(text)
    # MeoOS has no loader of its own for Linux programs: each names the one in the package
    patched = 0
    for source, target in moves:
        path = os.path.join(out, target)
        if interpreter(path):
            subprocess.run(['patchelf', '--set-interpreter', f'{LIBRARY}/{loader}', path], check=True)
            patched += 1
    longest = max(len(t) for _, t in moves)
    total = sum(os.path.getsize(os.path.join(out, t)) for _, t in moves)
    print(f'{len(moves)} files, {total >> 20} MiB in {out}, {patched} programs name {LIBRARY}/{loader}, '
          f'longest path {longest}')


def dynamic(path):
    """(the libraries an ARM64 or x86-64 ELF file names, its soname or None), or None for another file."""
    with open(path, 'rb') as file:
        data = file.read()
    if data[:6] != b'\x7fELF\x02\x01' or struct.unpack_from('<H', data, 18)[0] not in (183, 62):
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


commands = {'toolchain': (toolchain, 1, 1), 'engine': (engine, 1, 4), 'sysroot': (sysroot, 2, 2), 'tree': (tree, 3, 3),
            'library': (library, 2, 2), 'check': (check, 1, 1)}
if len(sys.argv) < 2 or sys.argv[1] not in commands or not \
        commands[sys.argv[1]][1] <= len(sys.argv) - 2 <= commands[sys.argv[1]][2]:
    sys.exit(__doc__)
commands[sys.argv[1]][0](*sys.argv[2:])
