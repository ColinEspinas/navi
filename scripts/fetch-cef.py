#!/usr/bin/env python3
"""Puts the CEF we build where Navi's build looks for CEF.

    python3 scripts/fetch-cef.py

`cef.lock.json`, at the top of the repository, names the CEF version the
`cef` crate is for and, for each system we build CEF for, the archive of a
release of our fork of CEF and its SHA-256 (see ADR 0006 and
docs/releasing.md). This downloads the archive of the system it runs on,
checks it is the one named, and unpacks it under `CEF_PATH` (`.cef` by
default) as the build expects it. Nothing is done when it is there already,
nor on a system the file names no archive for: the build then takes CEF as
it is published, which the `cef` crate downloads by itself.

`NAVI_CEF_URL` names another place to take the archive from, a file too
(`file:///...`), and `NAVI_CEF_SHA256` its checksum, to try a build before
it is published.
"""
import hashlib, json, os, platform, shutil, sys, tarfile, tempfile, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def main():
  lock = json.load(open(os.path.join(ROOT, 'cef.lock.json')))
  system = {'Darwin': 'macos', 'Windows': 'windows', 'Linux': 'linux'}[platform.system()]
  arm = platform.machine().lower() in ('arm64', 'aarch64')
  name = '%s-%s' % (system, 'arm64' if arm else 'x64')
  archive = lock['archives'].get(name)
  if archive is None:
    print('no CEF of ours for %s: the build takes CEF as it is published' % name)
    return
  url = os.environ.get('NAVI_CEF_URL', archive['url'])
  sha256 = os.environ.get('NAVI_CEF_SHA256', archive['sha256'])
  cef = os.environ.get('CEF_PATH', os.path.join(ROOT, '.cef'))
  # The folder the `cef` crate looks in: <version>/cef_<system>_<processor>.
  into = os.path.join(cef, lock['version'], 'cef_%s_%s' % (system, 'aarch64' if arm else 'x86_64'))
  mark = os.path.join(into, '.navi-cef-sha256')
  if os.path.exists(mark) and open(mark).read().strip() == sha256:
    print('our CEF is there already: %s' % into)
    return

  print('fetching %s' % url)
  with tempfile.TemporaryDirectory() as scratch:
    path = os.path.join(scratch, 'cef.tar.bz2')
    digest = hashlib.sha256()
    with urllib.request.urlopen(url) as source, open(path, 'wb') as target:
      for block in iter(lambda: source.read(1 << 20), b''):
        digest.update(block)
        target.write(block)
    if digest.hexdigest() != sha256:
      sys.exit('the archive is not the one expected: %s, not %s' % (digest.hexdigest(), sha256))
    shutil.rmtree(into, ignore_errors=True)
    os.makedirs(into)
    with tarfile.open(path) as tar:
      # The archive is ours and was just checked: its links are kept.
      try:
        tar.extractall(into, filter='fully_trusted')
      except TypeError:  # A Python before 3.12 has no filters.
        tar.extractall(into)
  if not os.path.exists(os.path.join(into, 'archive.json')):
    sys.exit('the archive does not hold a CEF as the build expects it')
  open(mark, 'w').write(sha256 + '\n')
  print('our CEF is in %s' % into)


if __name__ == '__main__':
  main()
