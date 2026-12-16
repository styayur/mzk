"""Verify the release archive against this checkout on a native runner."""
import hashlib, json, os, pathlib, subprocess, tomllib, zipfile

Path = pathlib.Path
version = tomllib.loads(Path('Cargo.toml').read_text())['package']['version']
assert os.environ['GITHUB_REF_NAME'] == 'v' + version
name = f"mzk-{version}-{os.sys.argv[1]}"
archive = Path('public', name + '.zip')
assert hashlib.sha256(archive.read_bytes()).hexdigest() == archive.with_suffix('.sha256').read_text().split()[0]
with zipfile.ZipFile(archive) as z:
    assert z.testzip() is None
    for item in z.namelist():
        assert item.startswith(name + '/') and '..' not in Path(item).parts
    z.extractall('public')
root = Path('public', name)
exe = root / ('mzk.exe' if os.name == 'nt' else 'mzk')
exe.chmod(0o755)
if os.name == 'nt':
    assert (root / 'mzk-tray.exe').is_file()
assert subprocess.check_output([exe, '--version']).decode().strip() == 'mzk ' + version
assert json.loads(subprocess.check_output([exe, 'machine-v1', '{"op":"capabilities"}']))['api'] == 1
