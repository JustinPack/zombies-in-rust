"""Local Rustoid server and optional NoSteam client. See MASTER.md."""
import ctypes
import hashlib
import json
import msvcrt
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import time
from datetime import datetime

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
RUN = ROOT / 'runtime'
PACK, DB, CLIENT = RUN / 'world', RUN / 'demo.sqlite', RUN / 'client'
RELEASE = ROOT / 'target/release/zomboid-rust-native.exe'
BASELINE = ROOT / 'baseline/zomboid-rust-native.exe'
DEPLOYED = RUN / 'launcher-native.exe'
GAME = Path(os.environ['ProgramFiles(x86)']) / 'Steam/steamapps/common/ProjectZomboid'
JAVA = GAME / 'jre64/bin/javaw.exe'
LOGS = ROOT / 'logs'
WORLD = 'bbc3b24a6187af4e81b0d5f9a3f844dd66fe6ce725ef67a3c1bbdb6dc8963ebc'
PORT = '61853'
ADDRESS = '127.0.0.1:' + PORT
HIDDEN = sp.CREATE_NO_WINDOW


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def read_pid(path):
    return int(path.read_text(encoding='ascii').strip()) if path.exists() else 0


def process_image(pid):
    """Check the executable too. Windows recycles PIDs."""
    if not pid:
        return None
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    kernel.OpenProcess.restype = ctypes.c_void_p
    handle = ctypes.c_void_p(kernel.OpenProcess(0x1000, False, pid))
    if not handle:
        return None
    try:
        buf = ctypes.create_unicode_buffer(32768)
        size = ctypes.c_uint(len(buf))
        if kernel.QueryFullProcessImageNameW(handle, 0, buf, ctypes.byref(size)):
            return Path(buf.value)
    finally:
        kernel.CloseHandle(handle)
    return None


def listener():
    netstat = Path(os.environ['SystemRoot']) / 'System32/netstat.exe'
    output = sp.check_output([netstat, '-ano', '-p', 'udp'], creationflags=HIDDEN)
    for line in output.decode('ascii', 'replace').splitlines():
        fields = line.split()
        if len(fields) >= 4 and fields[0] == 'UDP' and fields[1] in (ADDRESS, '0.0.0.0:' + PORT):
            if fields[1] != ADDRESS:
                raise RuntimeError('Another server is using UDP port ' + PORT)
            return int(fields[-1])
    return 0


def current_server():
    pid = listener()
    if not pid:
        return None
    image = process_image(pid)
    if image == DEPLOYED:
        folder = LOGS / (HERE / 'current.txt').read_text(encoding='ascii').strip()
        if folder.parent == LOGS and pid == read_pid(folder / 'server.pid'):
            return pid, folder, folder / 'stop'
    raise RuntimeError(f'{ADDRESS} is already in use by another process (PID {pid}).')


def server_args():
    return [DEPLOYED, 'serve', PACK, WORLD, DB, PORT]


def host(folder):
    """Keep the host's stdin open even after the launcher window closes."""
    with (folder / 'server.log').open('xb', buffering=0) as log:
        proc = sp.Popen(server_args(), cwd=RUN, stdin=sp.PIPE, stdout=log,
                        stderr=sp.STDOUT, creationflags=HIDDEN)
        try:
            (folder / 'server.pid').write_text(str(proc.pid), encoding='ascii')
            while proc.poll() is None and not (folder / 'stop').exists():
                time.sleep(0.4)
        finally:
            if proc.poll() is None:
                proc.communicate(b'quit\n')
        print('Server exit code', proc.returncode, datetime.now())
        return proc.returncode


def choose_build():
    for exe in (RELEASE, BASELINE):
        if exe.is_file():
            return exe
    raise FileNotFoundError(f'Neither {RELEASE} nor {BASELINE} exists.')


def start_server():
    source = choose_build()
    folder = LOGS / datetime.now().strftime('%Y-%m-%d_%H-%M-%S_%f')
    folder.mkdir(parents=True)
    print('Starting server from', source)
    print('Session logs:', folder)
    fingerprint = digest(source)
    if source != DEPLOYED and (not DEPLOYED.exists() or digest(DEPLOYED) != fingerprint):
        # Keep the release and the baseline unlocked during play.
        staging = RUN / 'launcher-native.exe.new'
        shutil.copyfile(source, staging)
        if digest(staging) != fingerprint:
            raise RuntimeError('Build changed during deployment. Wait for the build to finish.')
        staging.replace(DEPLOYED)
    (HERE / 'current.txt').write_text(folder.name, encoding='ascii')
    with (folder / 'supervisor.log').open('xb') as control:
        control.write(f'Build: {source}\nSHA256: {fingerprint}\nAddress: {ADDRESS}\n'.encode())
        control.flush()
        helper = sp.Popen([sys.executable, '-I', '-B', '-u', Path(__file__).resolve(),
                           '--host', folder.name], cwd=RUN, stdin=sp.DEVNULL, stdout=control,
                          stderr=sp.STDOUT, creationflags=HIDDEN)
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        if helper.poll() is not None:
            raise RuntimeError(f'Server stopped during startup. See {folder}')
        pid = read_pid(folder / 'server.pid')
        if pid and listener() == pid and process_image(pid) == DEPLOYED:
            return pid, folder, folder / 'stop'
        time.sleep(0.4)
    (folder / 'stop').touch()
    raise RuntimeError(f'Server readiness timed out. Stop requested. See {folder}')


def client_args():
    config = json.loads((GAME / 'ProjectZomboid64.json').read_text(encoding='utf-8-sig'))
    if config['mainClass'] != 'zombie/gameStates/MainScreenState' or config['classpath'] != ['.', 'projectzomboid.jar']:
        raise RuntimeError('Unexpected Project Zomboid launcher configuration.')
    if digest(GAME / 'projectzomboid.jar') != '3c4a7c5f149d784758c6fb5f8fa85f3a21d572e38bc081400e89035f8120d287':
        raise RuntimeError('The installed client no longer matches the 42.22.2 test world.')
    vm = [arg for arg in config['vmArgs'] if not arg.startswith(('-Dzomboid.steam=', '-Dzomboid.znetlog='))]
    return [JAVA, *vm, '-XX:+UseZGC', f'-XX:ErrorFile={CLIENT}/hs_err_pid%p.log',
            f'-Duser.home={CLIENT / "home"}', f'-Djava.io.tmpdir={CLIENT}',
            '-Dzomboid.steam=0', '-Dzomboid.znetlog=0', '-cp', ';'.join(config['classpath']),
            config['mainClass'].replace('/', '.'), '-nosteam', '-novoip',
            f'-cachedir={CLIENT / "cache"}', '+connect', ADDRESS]


def start_client(args, folder):
    client_pid = CLIENT / 'client.pid'
    if process_image(read_pid(client_pid)) == JAVA:
        print('The test client is already open.')
        return
    env = os.environ.copy()
    env.update(TEMP=str(CLIENT), TMP=str(CLIENT))
    env['PATH'] = os.pathsep.join(map(str, [GAME, GAME / 'win64', JAVA.parent, env['PATH']]))
    log = folder / datetime.now().strftime('client_%Y-%m-%d_%H-%M-%S_%f.log')
    with log.open('xb') as out:
        game = sp.Popen(args, cwd=GAME, env=env, stdin=sp.DEVNULL, stdout=out, stderr=sp.STDOUT)
    client_pid.write_text(str(game.pid), encoding='ascii')
    time.sleep(2)
    if game.poll() is not None:
        raise RuntimeError(f'Client stopped during startup. See {log}')
    print('Opened NoSteam 42.22.2 with VOIP disabled. Sign in in the game.')


def stop_server(session):
    if session is None:
        print('No local test server is running.')
        return
    pid, folder, stop = session
    if current_server() != session:
        raise RuntimeError('Server changed. No stop request sent.')
    stop.touch()
    print('Requested a graceful save and shutdown...')
    for _ in range(80):
        time.sleep(0.25)
        if process_image(pid) != DEPLOYED:
            print('Server stopped. Logs:', folder)
            return
    raise RuntimeError(f'Shutdown still pending. Check {folder}')


def launch(mode):
    session = current_server()
    if mode == '--stop':
        return stop_server(session)
    files = [DB, PACK / 'stock-world.data', PACK / 'stock-starter.data', PACK / 'stock-terrain.data']
    if mode != '--server-only':
        files.extend([JAVA, GAME / 'RakNet64.dll', GAME / 'ZNetNoSteam64.dll'])
    for path in files:
        if not path.is_file():
            raise FileNotFoundError(path)
    if digest(PACK / 'stock-world.data') != WORLD:
        raise RuntimeError('Test world fingerprint mismatch. No changes made.')
    args = None if mode == '--server-only' else client_args()
    LOGS.mkdir(exist_ok=True)
    if args is not None:
        for subdir in ('home', 'cache/Logs'):
            (CLIENT / subdir).mkdir(parents=True, exist_ok=True)
    print('Local test world:', ADDRESS)
    if mode == '--check':
        print('Next build:', choose_build())
        print('World, NoSteam client and configuration checked.')
        print('Server:', session[:2] if session else 'off')
        return
    if session:
        print('Reusing server PID', session[0])
    else:
        session = start_server()
    _, folder, stop = session
    if stop.exists():
        raise RuntimeError('The server is shutting down. Wait before restarting.')
    (LOGS / 'Latest.txt').write_text(str(folder / 'server.log') + '\n', encoding='utf-8')
    print('Server log:', folder / 'server.log')
    if args is not None:
        print('Game logs: ', CLIENT / 'cache/Logs')
    accounts = RUN / 'local-accounts.json'
    if sys.stdout.isatty() and accounts.is_file():
        print('\nLeave Server Password blank. Use one of these local accounts:\n')
        print('   Character             Username            Account password')
        for name, username, password in json.loads(accounts.read_text(encoding='utf-8')):
            print(f'   {name:21} {username:19} {password}')
        print()
    if args is not None:
        start_client(args, folder)
    return session


def main():
    if len(sys.argv) == 3 and sys.argv[1] == '--host':
        folder = LOGS / sys.argv[2]
        if folder.parent != LOGS or not folder.is_dir():
            raise ValueError('Invalid log folder')
        return host(folder)
    if sys.argv[1:] not in ([], ['--check'], ['--stop'], ['--server-only']):
        raise ValueError('Usage: Start-Zomboid.cmd [--check | --stop | --server-only]')
    # Serialize double-clicks only during launch, never while waiting for the player.
    with (HERE / 'launch.lock').open('a+b') as lock:
        try:
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError:
            raise RuntimeError('Another launch is already in progress.') from None
        session = launch(sys.argv[1] if len(sys.argv) > 1 else '')
    if session and sys.stdin.isatty():
        answer = input('\nEnter closes this window and leaves the server running. Type STOP to save and stop: ')
        if answer.strip().upper() == 'STOP':
            stop_server(session)


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as exc:
        print('Launcher error:', exc, file=sys.stderr)
        sys.exit(1)
