"""Audit a Git tree, including new files, without changing the real index."""
import argparse
from contextlib import contextmanager
from contextvars import ContextVar
import datetime
import hashlib
import json
import os
from pathlib import Path
import posixpath
import re
import shutil
import subprocess
import tempfile
from urllib.parse import unquote

try:
    import tomllib
except ModuleNotFoundError:  # Python 3.10
    try:
        import tomli as tomllib
    except ModuleNotFoundError:
        raise SystemExit('Python 3.10 requires tomli: python -m pip install tomli')

MODULES = {'bluetooth', 'ancs', 'notifications', 'app-rules', 'updates', 'ui', 'diagnostics'}
PREFIX = 'docs/modules/'
ROOT = Path(__file__).resolve().parents[1]
_objects = ContextVar('git_objects', default=None)


def git(*args, env=None, input_bytes=None):
    if _objects.get():
        env = dict(os.environ if env is None else env, **_objects.get())
    return subprocess.check_output(['git', *args], env=env, input=input_bytes).decode('utf-8')


@contextmanager
def isolated_snapshots():
    """Keep newly hashed blobs/trees private to this invocation, including failed audits."""
    objects = git('rev-parse', '--path-format=absolute', '--git-path', 'objects').strip()
    alternates = os.environ.get('GIT_ALTERNATE_OBJECT_DIRECTORIES')
    with tempfile.TemporaryDirectory() as tmp:
        token = _objects.set(dict(GIT_OBJECT_DIRECTORY=tmp,
                                  GIT_ALTERNATE_OBJECT_DIRECTORIES=os.pathsep.join(
                                      filter(None, (objects, alternates)))))
        try:
            yield
        finally:
            _objects.reset(token)


def snapshot(staged=False):
    if not _objects.get():
        raise ValueError('snapshot requires isolated_snapshots()')
    # Keep the user's selected hunks intact. No commit, ref or checkout changes.
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(tmp) / 'index'))
        shutil.copyfile(git('rev-parse', '--git-path', 'index').strip(), env['GIT_INDEX_FILE'])
        # Check the exact index copy used below. Sparse checkout can clear the
        # skip-worktree bit for present files, so check the mode separately.
        if git('config', '--bool', '--default', 'false', 'core.sparseCheckout', env=env).strip() == 'true':
            raise ValueError('NOT REVIEWED: sparse checkout; use a complete checkout')
        entries = git('ls-files', '-v', '-z', '--sparse', env=env).split('\0')
        if any(entry and (entry[0].islower() or entry[0] == 'S') for entry in entries):
            raise ValueError('NOT REVIEWED: assume-unchanged or skip-worktree; inspect git ls-files -v')
        staged_tree = git('write-tree', env=env).strip()
        if staged:
            return staged_tree
        # A copied index has a new mtime, so Git can miss same-size edits in
        # the original timestamp tick. Seed a fresh index without stat data.
        env['GIT_INDEX_FILE'] = str(Path(tmp) / 'workspace')
        git('read-tree', staged_tree, env=env)
        git('-c', 'core.safecrlf=false', 'add', '-A', '--', '.', env=env)
        return git('write-tree', env=env).strip()


class Tree:
    def __init__(self, ref):
        self.id = git('rev-parse', '--verify', '--end-of-options', ref + '^{tree}').strip()
        self.files = {}
        for entry in git('ls-tree', '-rz', self.id).split('\0')[:-1]:
            meta, path = entry.split('\t', 1)
            self.files[path] = meta
        self.cache = {}

    def read(self, path):
        if path not in self.files:
            raise ValueError('missing file: ' + path)
        if path not in self.cache:
            self.cache[path] = git('cat-file', 'blob', self.id + ':' + path)
        return self.cache[path]

    def digest(self, files):
        rows = []
        for path in sorted(files):
            if path not in self.files or not self.files[path].startswith('100'):
                raise ValueError('missing or non-regular source: ' + path)
            rows.append(path + '\t' + self.files[path])
        return hashlib.sha256('\n'.join(rows).encode()).hexdigest()


def parse(text):
    # Restricted YAML: unquoted scalars and one-line JSON arrays, no dependencies.
    if not text.startswith('---\n') or '\n---\n' not in text[4:]:
        raise ValueError('missing front matter')
    header, body = text[4:].split('\n---\n', 1)
    meta = {}
    for line in header.splitlines():
        key, _, value = line.partition(': ')
        if not value.strip() or key in meta:
            raise ValueError('invalid or duplicate metadata: ' + key)
        meta[key] = value.strip()
    for key in ['source_files', 'related_files']:
        paths = json.loads(meta[key])
        if not isinstance(paths, list) or any(not isinstance(p, str) for p in paths):
            raise ValueError('invalid ' + key)
        meta[key] = paths
    return meta, body


def check_links(tree, path, text):
    for url in re.findall(r'\]\(([^)\s]+)\)', re.sub(r'```.*?```', '', text, flags=re.S)):
        if url.startswith(('http:', 'https:', 'mailto:')):
            continue
        name, _, anchor = unquote(url).partition('#')
        dst = posixpath.normpath(posixpath.join(posixpath.dirname(path), name)) if name else path
        if dst not in tree.files:
            raise ValueError(f'{path}: missing link {url}')
        if not anchor:
            continue
        target = tree.read(dst)
        match = re.fullmatch(r'L(\d+)(?:-L(\d+))?', anchor)
        if match:
            start, end = match.groups()
            if 1 <= int(start) <= int(end or start) <= len(target.splitlines()):
                continue
        elif f'id="{anchor}"' in target or anchor in {
            re.sub(r'[^\w -]', '', heading.lower()).replace(' ', '-')
            for heading in re.findall(r'^#+ (.+)$', target, re.M)
        }:
            continue
        raise ValueError(f'{path}: invalid anchor {url}')


def audit(tree, base, release=None):
    index = tree.read('docs/INDEX.md')
    paths = {p for p in tree.files if p.startswith(PREFIX) and p.endswith('.md')}
    expected = {PREFIX + m + '.md' for m in MODULES}
    if paths != expected:
        raise ValueError(f'module set mismatch: {sorted(paths ^ expected)}')
    sources, pending = set(), []
    for path in sorted(paths):
        module = Path(path).stem
        meta, body = parse(tree.read(path))
        if (meta['module'], meta['type'], meta['status']) != (module, 'implementation', 'current'):
            raise ValueError('invalid module identity: ' + path)
        if not meta['source_files'] or f'](modules/{module}.md)' not in index:
            raise ValueError('missing sources or index entry: ' + path)
        if not re.fullmatch(r'\d+\.\d+\.\d+(?:-[\w.-]+)?', meta['reviewed_version']):
            raise ValueError('invalid reviewed_version: ' + path)
        datetime.date.fromisoformat(meta['last_reviewed'])
        note = ''.join(meta['review_note'].split())
        if len(note) < 8 or len(body.strip()) < 120:
            raise ValueError('missing substantive body or review note: ' + path)
        sources.update(meta['source_files'])
        files = meta['source_files'] + meta['related_files']
        digest = tree.digest(files)
        old, prev = parse(base.read(path)) if path in base.files else ({}, '')
        involved = set(files + old.get('source_files', []) + old.get('related_files', []))
        changed = sorted(p for p in involved if tree.files.get(p) != base.files.get(p))
        body_changed = ''.join(body.split()) != ''.join(prev.split())
        if digest != meta['source_digest']:
            pending.append(f'{module}: stale digest; check {changed or files}')
        elif changed and not body_changed and ''.join(old['review_note'].split()) == note:
            pending.append(f'{module}: update body or explain no impact in review_note')
        else:
            print(f'{module}: OK', ', '.join(changed))
    unmapped = {p for p in tree.files if p.startswith('src/') and p.endswith('.rs')} - sources
    if unmapped:
        pending.append(f'unmapped Rust files: {sorted(unmapped)}')
    if pending:
        raise ValueError('\n'.join(pending))
    for p in sorted(tree.files):
        if p.endswith('.md') and (p.startswith(('docs/modules/', 'docs/architecture/', 'docs/development/',
                                                 'docs/proposals/', 'docs/troubleshooting/', 'docs/adr/'))
                                  or p in ('docs/INDEX.md', 'AGENTS.md')):
            check_links(tree, p, tree.read(p))
    if release:
        if not re.fullmatch(r'v\d+\.\d+\.\d+', release):
            raise ValueError('expected stable tag vX.Y.Z')
        if version(tree) != release[1:]:
            raise ValueError('release tag does not match package version')
        if not tree.read(f'docs/releases/{release}.md').strip():
            raise ValueError('missing release notes')
        record = json.loads(tree.read(f'docs/reviews/{release}.json'))
        for m in MODULES:
            doc = PREFIX + m + '.md'
            reason = record[m]['result']
            if (record[m]['digest'] != tree.digest([doc]) or not isinstance(reason, str)
                    or len(''.join(reason.split())) < 8):
                raise ValueError('missing or stale release review: ' + m)
    print('Docs OK. Tree:', tree.id)


def version(tree):
    package = tomllib.loads(tree.read('Cargo.toml')).get('package')
    value = package.get('version') if isinstance(package, dict) else None
    if not isinstance(value, str) or not value.strip():
        raise ValueError('Cargo.toml requires an explicit string for package.version')
    return value


def prior_release(ref='HEAD', candidate=None, requested=None):
    commit = git('rev-parse', '--verify', '--end-of-options', ref + '^{commit}').strip()
    stable = r'v(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)'
    tags = git('tag', '--merged', commit, '--sort=-v:refname').splitlines()
    current = set(git('tag', '--points-at', commit).splitlines())
    previous = next((t for t in tags if re.fullmatch(stable, t) and t not in current), None)
    if not previous or (requested and requested != previous):
        raise ValueError(f'expected previous reachable stable tag: {previous}')
    base = 'refs/tags/' + previous
    if Tree(base).id == Tree(commit).id:
        raise ValueError('NOT REVIEWED: empty release range')
    if candidate:
        if not re.fullmatch(stable, candidate) or 'v' + version(Tree(commit)) != candidate:
            raise ValueError('expected stable candidate matching Cargo.toml')
        if tuple(map(int, candidate[1:].split('.'))) <= tuple(map(int, previous[1:].split('.'))):
            raise ValueError('release must advance the previous stable version')
        if any(re.fullmatch(stable, t) and t != candidate for t in current):
            raise ValueError('another stable tag already points at candidate')
    return base


def confirm_published(base):
    tag = base.removeprefix('refs/tags/')
    repo = os.environ['GITHUB_REPOSITORY']
    if not re.fullmatch(r'[A-Za-z0-9-]+/[A-Za-z0-9_.-]+', repo):
        raise ValueError('expected GitHub owner/repository')
    release = json.loads(subprocess.check_output([
        'gh', 'release', 'view', tag, '--repo', repo,
        '--json', 'tagName,isDraft,isPrerelease,publishedAt'], timeout=30))
    if (release['tagName'] != tag or release['isDraft'] is not False
            or release['isPrerelease'] is not False or not release['publishedAt']):
        raise ValueError(f'baseline is not a published stable GitHub Release: {tag}')
    print('Confirmed published baseline:', tag)


def stamp(tree, module, reason):
    if not reason or len(''.join(reason.split())) < 8 or '\n' in reason or '\r' in reason:
        raise ValueError('supply a specific single-line --reason (8+ characters)')
    path = PREFIX + module + '.md'
    text = tree.read(path)
    meta, _ = parse(text)
    fields = dict(last_reviewed=datetime.date.today().isoformat(), reviewed_version=version(tree),
                  source_digest=tree.digest(meta['source_files'] + meta['related_files']), review_note=reason)
    header, body = text.split('\n---\n', 1)
    for k, v in fields.items():
        header = re.sub('^' + k + ': .*$', lambda _: f'{k}: {v}', header, flags=re.M)
    Path(path).write_text(header + '\n---\n' + body, encoding='utf8', newline='\n')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--base')
    parser.add_argument('--release')
    parser.add_argument('--confirm-published', action='store_true')
    parser.add_argument('--reason')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--staged', action='store_true')
    mode.add_argument('--ref')
    mode.add_argument('--stamp', choices=sorted(MODULES))
    mode.add_argument('--release-template', action='store_true')
    args = parser.parse_args()
    if args.confirm_published and (not args.release or not args.ref):
        parser.error('--confirm-published requires --release and --ref')
    try:
        target = Tree(args.ref or snapshot(args.staged))
        if args.stamp:
            stamp(target, args.stamp, args.reason)
        elif args.release_template:
            print(json.dumps({m: dict(digest=target.digest([PREFIX + m + '.md']), result='')
                              for m in sorted(MODULES)}, indent=2))
        else:
            base = args.base or 'HEAD'
            if args.release:
                base = prior_release(args.ref or 'HEAD', args.release, args.base)
                if args.confirm_published:
                    confirm_published(base)
                else:
                    print('Offline tag baseline only; verify GitHub Release separately:', base)
            audit(target, Tree(base), args.release)
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as e:
        raise SystemExit(f'Docs FAILED: {e}')


if __name__ == '__main__':
    os.chdir(ROOT)
    with isolated_snapshots():
        main()
