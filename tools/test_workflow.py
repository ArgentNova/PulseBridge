"""Local, offline regression tests. Never invoke a model or write the user's index."""
import contextlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from argparse import Namespace
from unittest.mock import patch

from check_docs import (ROOT, Tree, audit, confirm_published, isolated_snapshots, parse,
                        snapshot, stamp, MODULES, PREFIX, prior_release, version)
from check_record import validate
from review import (AGENT, ContextOverflow, agent_spec, context, prepare_directory, result,
                    review_input, run, validate_agent, validate_batches, verdict)


def git(*args):
    # Fixture mutations must be visible to child processes, outside the snapshot store.
    return subprocess.check_output(['git', *args]).decode('utf8')


def package(number):
    Path('Cargo.toml').write_text(f'[package]\nname = "fixture"\nversion = "{number}"\n')


def release_record(tree):
    return {m: dict(digest=tree.digest([PREFIX + m + '.md']), result='checked test fixture')
            for m in MODULES}


class Workflow(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(tmp.name)
        env = {k: v for k, v in os.environ.items() if not k.startswith('GIT_')}
        clean = patch.dict(os.environ, env, clear=True)
        clean.start()
        self.addCleanup(clean.stop)
        git('init', '-q')
        git('config', 'core.autocrlf', 'false')
        git('config', 'core.safecrlf', 'false')
        git('config', 'core.hooksPath', '.githooks')
        for d in ['src', 'docs', 'tools', '.github', '.githooks', '.opencode/agents']:
            shutil.copytree(ROOT / d, d, ignore=shutil.ignore_patterns('__pycache__'))
        for f in ['.gitattributes', 'AGENTS.md', 'build.ps1', 'Cargo.toml']:
            shutil.copyfile(ROOT / f, f)
        if os.name != 'nt':
            for p in Path('.githooks').iterdir():
                p.chmod(0o755)
        git('add', '.')
        self.base = Tree(git('write-tree').strip())
        objects = isolated_snapshots()
        objects.__enter__()
        self.addCleanup(objects.__exit__, None, None, None)
        self.store = Path('.git/pulsebridge-reviews')
        self.src = Path('src/connection.rs')
        self.doc = Path(PREFIX + 'bluetooth.md')
        self.out = contextlib.redirect_stdout(io.StringIO())
        self.out.__enter__()
        self.addCleanup(self.out.__exit__, None, None, None)

    def change(self):
        with self.src.open('a', encoding='utf8') as f:
            f.write('\n// example\n')

    def stamp_connection(self, note):
        tree = Tree(snapshot())
        for module in ('bluetooth', 'diagnostics'):
            stamp(tree, module, note)

    def test_staged_isolated_and_new_files(self):
        self.change()
        git('add', str(self.src))
        self.stamp_connection('Only a comment was changed.')
        audit(Tree(snapshot()), self.base)
        with self.assertRaisesRegex(ValueError, 'stale digest'):
            audit(Tree(snapshot(True)), self.base)
        Path('src/new.rs').write_text('')
        with self.assertRaisesRegex(ValueError, 'unmapped'):
            audit(Tree(snapshot()), self.base)

    def test_special_index_flags_block_snapshots_without_mutating_index(self):
        self.seed()
        for flag in ('assume-unchanged', 'skip-worktree'):
            git('update-index', '--' + flag, str(self.src))
            self.change()
            index = Path('.git/index').read_bytes()
            for staged in (True, False):
                with self.assertRaisesRegex(ValueError, flag):
                    snapshot(staged)
            self.assertEqual(Path('.git/index').read_bytes(), index)
            self.assertEqual(Tree('HEAD').id, self.base.id)
            git('update-index', '--no-' + flag, str(self.src))
            git('restore', str(self.src))
        git('config', 'core.sparseCheckout', 'true')
        with self.assertRaisesRegex(ValueError, 'sparse checkout'):
            snapshot()

    def same_tick_edit(self):
        # Emulate coarse timestamps without sleeping or changing the system clock.
        git('config', 'core.trustctime', 'false')
        git('config', 'core.checkStat', 'minimal')
        tick = (1700000000, 1700000000)
        original = self.src.read_bytes()
        os.utime(self.src, tick)
        git('add', str(self.src))
        self.src.write_bytes(b'X' + original[1:])
        os.utime(self.src, tick)
        os.utime('.git/index', tick)
        return Path('.git/index').read_bytes()

    def test_same_tick_edit_rehashed_without_changing_index(self):
        self.seed()
        before = self.same_tick_edit()
        self.assertNotEqual(Tree(snapshot()).id, self.base.id)
        path = self.src.as_posix()
        self.assertEqual(Tree(snapshot()).files[path].split()[-1], git('hash-object', path).strip())
        self.assertEqual(snapshot(True), self.base.id)
        self.assertEqual(Path('.git/index').read_bytes(), before)

    @unittest.skipUnless(shutil.which('powershell') and shutil.which('cargo'), 'PowerShell + Rust needed')
    def test_full_recompiles_equal_mtime_source(self):
        # No dependencies, radios, recursive tests or model. Prime an old passing
        # build, then require a real assertion failure after documentation passes.
        Path('tools/test_workflow.py').write_text('raise RuntimeError("unexpected nested tests")\n')
        Path('Cargo.toml').write_text('[package]\nname="same_tick"\nversion="0.1.0"\n'
                                      'edition="2021"\nautobins=false\n')
        source = Path('src/lib.rs')
        code = '#[test]\nfn fresh_source() {\n    assert_eq!(1, 1);\n}\n'
        source.write_text(code, newline='\n')
        tick = (1700000000, 1700000000)
        os.utime(source, tick)
        cache = str(Path('.git/old-build').resolve())
        env = dict(os.environ, CARGO_TARGET_DIR=cache, CARGO_BUILD_BUILD_DIR=cache, CARGO_NET_OFFLINE='true')
        warm = subprocess.run(['cargo', 'test', '--offline'], env=env, capture_output=True)
        self.assertEqual(warm.returncode, 0, warm.stderr)
        stamp(Tree(snapshot()), 'ancs', 'Baseline Rust test fixture.')
        git('add', '.')
        self.base = Tree(git('write-tree').strip())
        self.seed()
        source.write_text(code.replace('1, 1', '1, 2'), newline='\n')
        os.utime(source, tick)
        stamp(Tree(snapshot()), 'ancs', 'Changed the assertion without changing mtime.')
        proc = subprocess.run(['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
                               'tools/verify.ps1'], env=env, capture_output=True)
        output = proc.stdout + proc.stderr
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn(b'Docs OK', output)
        self.assertIn(b'fresh_source ... FAILED', output, output)
        self.assertFalse(list(self.store.glob('*.json')))
        self.assertFalse(Path('dist').exists())

    def test_missing_tomli_diagnostic(self):
        proc = subprocess.run([sys.executable, '-S', '-c',
                               "import sys; sys.path.insert(0, 'tools'); "
                               "sys.modules['tomllib'] = sys.modules['tomli'] = None; import check_docs"],
                              capture_output=True)
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn(b'python -m pip install tomli', proc.stderr)

    def test_manifest_package_version(self):
        path = Path('Cargo.toml')
        path.write_text('[dependencies.example]\nversion = "9.0.0"\n[package]\n'
                        "  version='1.2.3-dev.1' # actual version\nname='fixture'\n")
        tree = Tree(snapshot())
        for text in ['[dependencies.example]\nversion = "2"', '[package]\nname="fixture"',
                     '[package]\nversion=123', '[package]\nversion.workspace=true']:
            path.write_text(text)
            with self.assertRaisesRegex(ValueError, 'package.version'):
                version(Tree(snapshot()))
        self.assertEqual(version(tree), '1.2.3-dev.1')

    def test_date_digest_and_whitespace_are_insufficient(self):
        self.change()
        meta, _ = parse(self.doc.read_text('utf8'))
        with self.doc.open('a') as f:
            f.write('\n')
        note = meta['review_note']
        for gap in ['', ' ', '\t', '\u3000']:
            stamp(Tree(snapshot()), 'bluetooth', note[:2] + gap + note[2:])
            with self.assertRaisesRegex(ValueError, 'review_note'):
                audit(Tree(snapshot()), self.base)
        self.stamp_connection('Only a comment changed; timing remains identical.')
        audit(Tree(snapshot()), self.base)

    def test_deletion_and_duplicate(self):
        self.src.unlink()
        with self.assertRaisesRegex(ValueError, 'missing or non-regular'):
            audit(Tree(snapshot()), self.base)
        shutil.copyfile(self.doc, self.doc.with_name('duplicate.md'))
        with self.assertRaisesRegex(ValueError, 'module set'):
            audit(Tree(snapshot()), self.base)

    def test_bad_link(self):
        with self.doc.open('a') as f:
            f.write('\n[broken](ancs.md#does-not-exist)\n')
        with self.assertRaisesRegex(ValueError, 'invalid anchor'):
            audit(Tree(snapshot()), self.base)

    def seed(self):
        # Seed only this throwaway repository with a baseline commit object.
        oid = git('-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
                  'commit-tree', self.base.id, '-m', 'base').strip()
        git('update-ref', 'HEAD', oid)
        return oid

    def test_actual_hook_rejects_stale_docs_before_model(self):
        self.seed()
        self.change()
        git('add', str(self.src))
        run = subprocess.run(['git', 'hook', 'run', 'pre-commit'], capture_output=True)
        self.assertNotEqual(run.returncode, 0)
        self.assertIn(b'stale digest', run.stderr)

    def test_main_push_and_delete(self):
        oid = self.seed()
        # Git for Windows and Linux both pipe updates to pre-push over stdin.
        remote = Path('local-bare.git').resolve()
        git('init', '--bare', str(remote))
        git('--git-dir=' + str(remote), 'fetch', '-q', str(Path.cwd()), 'HEAD:refs/heads/main')
        for ref in [':refs/heads/main', oid + ':refs/heads/main']:
            if not ref.startswith(':'):
                git('--git-dir=' + str(remote), 'update-ref', '-d', 'refs/heads/main')
            p = subprocess.run(['git', 'push', '--dry-run', str(remote), ref], capture_output=True)
            self.assertNotEqual(p.returncode, 0)
            self.assertIn(b'topic branch', p.stderr)

    def test_pre_push_branches_and_tags(self):
        # The only destination is a bare repository in this test's temporary .git.
        remote = str(Path('.git/dry-run.git').resolve())
        git('init', '--bare', '-q', remote)
        root = self.seed()
        git('update-ref', 'refs/remotes/origin/main', root)
        git('tag', 'v0.1.0', root)

        def commit(parent):
            git('add', 'Cargo.toml', 'src', 'docs')
            return git('-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
                       'commit-tree', git('write-tree').strip(), '-p', parent, '-m', 'fixture').strip()

        def push(*refs, error=None):
            proc = subprocess.run(['git', 'push', '--dry-run', remote, *refs], capture_output=True)
            output = proc.stdout + proc.stderr
            self.assertEqual(proc.returncode == 0, error is None, output)
            if error:
                self.assertIn(error, output)
            return output

        initial_note = parse(self.doc.read_text('utf8'))[0]['review_note']
        self.change()
        stale = commit(root)
        self.stamp_connection('Only comments changed; no retry changes.')
        first = commit(root)
        self.change()
        self.stamp_connection(initial_note)
        second = commit(first)
        git('--git-dir=' + remote, 'fetch', '-q', str(Path.cwd()), first + ':refs/heads/topic')
        before = git('--git-dir=' + remote, 'show-ref')
        # The second change has the same note as main, but a new note vs topic.
        new = first + ':refs/heads/new'
        update = second + ':refs/heads/topic'
        self.assertIn(Tree(first).id.encode(), push(new))
        self.assertIn(Tree(second).id.encode(), push(update))
        push(second + ':refs/heads/new', error=b'review_note')
        push(stale + ':refs/heads/broken', error=b'stale digest')
        push(':refs/heads/topic')
        push(new, update, stale + ':refs/heads/broken', error=b'stale digest')

        package('1.0.0')
        Path('docs/releases/v1.0.0.md').write_text('release notes')
        record = Path('docs/reviews/v1.0.0.json')
        record.parent.mkdir(exist_ok=True)
        # Use the first revision with its valid note relative to the stable baseline.
        git('restore', '--source', first, '--staged', '--worktree', str(self.src), str(self.doc),
            PREFIX + 'diagnostics.md')
        record.write_text(json.dumps(release_record(Tree(snapshot()))))
        candidate = commit(first)
        git('-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
            'tag', '-a', 'v1.0.0', '-m', 'fixture', candidate)
        self.change()  # unrelated dirty worktree must not affect pushed objects
        good = 'refs/tags/v1.0.0:refs/tags/v1.0.0'
        self.assertIn(Tree(candidate).id.encode(), push(good))
        self.assertEqual(push(new, update, good).count(b'Docs OK. Tree:'), 3)
        push(candidate + ':refs/tags/v1.0.1', error=b'expected stable candidate')
        self.assertEqual(before, git('--git-dir=' + remote, 'show-ref'))

    @unittest.skipUnless(shutil.which('powershell'), 'Windows hook installer')
    def test_setup_preserves_existing_hooks(self):
        git('config', 'core.hooksPath', 'custom')
        cmd = ['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
               'tools/setup-hooks.ps1', '-EnableReview']
        self.assertIn(b'Existing hooksPath', subprocess.run(cmd, capture_output=True).stderr)
        git('config', '--unset', 'core.hooksPath')
        existing = Path('.git/hooks/commit-msg')
        existing.parent.mkdir(exist_ok=True)
        existing.write_text('existing')
        self.assertIn(b'Existing hooks found', subprocess.run(cmd, capture_output=True).stderr)
        self.assertEqual(existing.read_text(), 'existing')
        existing.unlink()
        # CI has no model CLI. This stub must never be invoked by installation.
        Path('opencode.cmd').write_text('@exit /b 99\n')
        os.environ['PATH'] = str(Path.cwd()) + os.pathsep + os.environ['PATH']
        before = snapshot()
        for _ in range(2):
            check = subprocess.run(cmd, capture_output=True)
            self.assertEqual(check.returncode, 0, check.stderr)
            self.assertEqual(snapshot(), before)
        self.assertEqual(git('config', '--get', 'core.hooksPath').strip(), '.githooks')
        self.assertEqual(git('config', '--local', '--get', 'pulsebridge.autoReview').strip(), 'true')
        self.test_actual_hook_rejects_stale_docs_before_model()
        Path('.githooks/pre-commit').unlink()
        self.assertIn(b'Missing .githooks/pre-commit', subprocess.run(cmd, capture_output=True).stderr)

    @unittest.skipUnless(shutil.which('powershell'), 'Windows hook installer')
    def test_hook_install_failure_restores_config(self):
        git('config', '--unset', 'core.hooksPath')
        git('config', 'pulsebridge.autoReview', 'false')
        Path('opencode.cmd').write_text('@exit /b 99\n')
        os.environ['PATH'] = str(Path.cwd()) + os.pathsep + os.environ['PATH']
        script = '''function git {
            $cmd = $args -join ' '
            if ($cmd -eq $env:FAIL_AT) { $global:LASTEXITCODE = 1; return }
            & git.exe @args
            $global:LASTEXITCODE = $LASTEXITCODE
        }
        & ./tools/setup-hooks.ps1 -EnableReview'''
        before, index = snapshot(), Path('.git/index').read_bytes()
        for fail in ['config --local pulsebridge.autoReview true', 'config --get pulsebridge.autoReview',
                     'hook run pre-push -- origin dry-run']:
            proc = subprocess.run(['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-Command', script],
                                  env=dict(os.environ, FAIL_AT=fail), capture_output=True)
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn(b'local settings restored', proc.stderr, proc.stderr)
            self.assertEqual(git('config', '--local', '--get', 'pulsebridge.autoReview').strip(), 'false')
            self.assertEqual(subprocess.run(['git', 'config', '--local', '--get', 'core.hooksPath']).returncode, 1)
            self.assertEqual(Path('.git/index').read_bytes(), index)
            self.assertEqual(snapshot(), before)

    def test_release_uses_all_parents_and_rejects_wrong_baseline(self):
        first = self.seed()
        def commit(*parents):
            git('add', 'Cargo.toml')
            return git('-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
                       'commit-tree', git('write-tree').strip(), '-m', 'fixture',
                       *(part for oid in parents for part in ['-p', oid])).strip()
        git('tag', 'v0.1.0', first)
        package('0.2.0')
        second = commit(first)
        git('tag', 'v0.2.0', second)
        git('tag', 'v0.3.0-rc.1', second)
        package('0.3.0')
        merged = commit(first, second)
        git('tag', 'v0.3.0', merged)
        package('9.0.0')
        git('tag', 'v9.0.0', commit(first))  # unrelated maintenance branch
        self.assertEqual(prior_release(merged, 'v0.3.0', 'v0.2.0'), 'refs/tags/v0.2.0')
        for wrong in [merged, 'HEAD', 'v0.1.0', 'v0.3.0-rc.1', 'v0.3.0']:
            with self.assertRaises(ValueError):
                prior_release(merged, 'v0.3.0', wrong)
        package('0.3.0')
        with self.assertRaisesRegex(ValueError, 'empty release range'):
            prior_release(commit(merged))

    @patch('check_docs.subprocess.check_output')
    @patch.dict(os.environ, GITHUB_REPOSITORY='Example/Fork')
    def test_release_must_be_published(self, gh):
        published = dict(tagName='v0.2.0', isDraft=False, isPrerelease=False, publishedAt='2026-01-01')
        base = 'refs/tags/v0.2.0'
        gh.return_value = json.dumps(published)
        confirm_published(base)
        self.assertEqual(gh.call_args.args[0][3], 'v0.2.0')
        self.assertEqual(gh.call_args.args[0][5], 'Example/Fork')
        with patch.dict(os.environ, GITHUB_REPOSITORY='Other/Project'):
            gh.return_value = json.dumps(dict(published, isDraft=True))
            with self.assertRaisesRegex(ValueError, 'not a published'):
                confirm_published(base)
            self.assertEqual(gh.call_args.args[0][5], 'Other/Project')
        for change in [dict(isDraft=True), dict(isPrerelease=True), dict(publishedAt=None),
                       dict(tagName='v0.1.0')]:
            gh.return_value = json.dumps(dict(published, **change))
            with self.assertRaisesRegex(ValueError, 'not a published'):
                confirm_published(base)
        gh.side_effect = subprocess.CalledProcessError(1, 'gh')  # tag without release / withdrawn
        with self.assertRaises(subprocess.CalledProcessError):
            confirm_published(base)

    def test_reviewer_permission_boundary(self):
        deny = dict(action='*', resource='*', effect='deny')
        allow = dict(action='read', resource='docs/*', effect='allow')
        agent = dict(id='reviewer', mode='all', system='Review', permissions=[deny])
        data = dict(location={'directory': str(ROOT)}, data=[agent])
        validate_agent(data, ROOT, 'Review')
        with self.assertRaises(ValueError):
            validate_agent(data, ROOT, 'Different instructions')
        for rules in [[allow], [deny, allow], [deny, dict(allow, resource='*')],
                      [deny, dict(allow, action='edit')], [deny, dict(allow, effect='ask')]]:
            agent['permissions'] = rules
            with self.assertRaises(ValueError):
                validate_agent(data, ROOT, 'Review')

    def test_isolate_project_instructions(self):
        spec = agent_spec(self.base)
        Path(AGENT).write_text('unapproved reviewer')
        with self.assertRaisesRegex(ValueError, 'approved version'):
            agent_spec(Tree(snapshot()))
        with tempfile.TemporaryDirectory() as tmp:
            parent = Path(tmp).resolve()
            for name in ('AGENTS.md', 'CLAUDE.md', 'opencode.json'):
                (parent / name).write_text('parent marker')
                with self.assertRaisesRegex(ValueError, 'clean temporary'):
                    prepare_directory(parent / 'child', spec)
                (parent / name).unlink()
            prepare_directory(parent / 'child', spec)
            self.assertEqual((parent / 'child' / AGENT).read_text('utf8'), spec)

    def test_snapshot_does_not_persist_rejected_files(self):
        self.seed()
        before = Path('.git/index').read_bytes()
        Path('private.log').write_text('isolated fixture content')
        blob = git('hash-object', 'private.log').strip()
        docs = subprocess.run([sys.executable, 'tools/check_docs.py'], capture_output=True)
        self.assertEqual(docs.returncode, 0, docs.stderr)
        with self.assertRaisesRegex(ValueError, 'unexpected file'):
            review_input(self.base, Tree(snapshot()), '', '')
        self.assertEqual(before, Path('.git/index').read_bytes())
        self.assertNotEqual(subprocess.run(['git', 'cat-file', '-e', blob], capture_output=True).returncode, 0)

    def test_context_uses_only_candidate_blobs(self):
        with Path('.git/info/exclude').open('a') as f:
            f.write('\ndocs/local.md\n')
        Path('docs/local.md').write_text('ignored-material')
        Path('docs/extra.md').write_text('untracked-project-material')
        tree = Tree(snapshot())
        self.src.write_text('later-workspace-material')
        material = review_input(self.base, tree, '', '', release=True)
        self.assertIn('untracked-project-material', material)
        self.assertIn('src/connection.rs', material)
        self.assertNotIn('later-workspace-material', material)
        self.assertNotIn('ignored-material', material)
        self.assertNotIn('untracked-project-material', context(tree))
        Path('docs/local.log').write_text('forbidden')
        with self.assertRaisesRegex(ValueError, 'unexpected file'):
            review_input(self.base, Tree(snapshot()), '', '')

    def test_release_record_pr_includes_unchanged_modules(self):
        record = Path('docs/reviews/v1.0.0.json')
        record.parent.mkdir(exist_ok=True)
        record.write_text(json.dumps(release_record(self.base)), 'utf8')
        Path('docs/extra.md').write_text('extra change')
        tree = Tree(snapshot())
        full = review_input(self.base, tree, '', '')
        split = ''.join(review_input(self.base, tree, '', '', batch=(i, i + 1)) for i in range(2))
        for material in (full, split):
            for module in MODULES:
                self.assertIn(f'--- {PREFIX}{module}.md ---', material)
            self.assertIn('--- src/ancs.rs ---', material)
            self.assertIn('--- tools/review.py ---', material)

    def begin(self, args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            run(Namespace(**dict(vars(args), begin=True, expected=None, staged=False)))
        args.expected = out.getvalue().strip()

    def candidate(self):
        self.seed()
        git('config', 'pulsebridge.autoReview', 'true')
        Path('docs/example.md').write_text('candidate')
        git('add', 'docs/example.md')
        args = Namespace(base='HEAD', staged=False, goal='test', tests='simulated', begin=False, release=None)
        self.begin(args)
        return args

    @patch('review.invoke')
    def test_start_of_verification_invalidates_prior_receipt(self, invoke):
        args = self.candidate()
        invoke.return_value = ('ses_mock', 'summary\nREVIEW: PASS', True)
        run(args)
        prior = args.expected
        self.begin(args)
        self.assertEqual(len(list(self.store.glob('*.json'))), 1)
        args.expected = prior
        with self.assertRaisesRegex(ValueError, 'superseded'):
            run(args)
        args.staged, args.expected = True, None
        with self.assertRaisesRegex(ValueError, 'incomplete'):
            run(args)
        invoke.assert_called_once()

    @patch('review.invoke')
    def test_rejection_cannot_be_overwritten_by_hook_or_retry(self, invoke):
        args = self.candidate()
        previous = 'P1: prior-report-marker\nREVIEW: CHANGES_REQUESTED'
        followup = 'P2: optional coverage\nP3: rare edge case\nREVIEW: PASS'
        invoke.side_effect = [('ses_reject', previous, False), ('ses_pass', followup, True)]
        with self.assertRaisesRegex(ValueError, 'changes requested'):
            run(args)
        history = next(self.store.glob('*.json'))
        original = history.read_bytes()
        next(self.store.glob('*.state')).unlink()
        args.goal = 'Recheck the prior finding and the revised example'
        with self.assertRaisesRegex(ValueError, 'rejected candidate'):
            self.begin(args)
        args.staged, args.expected = True, None
        with self.assertRaisesRegex(ValueError, 'rejected candidate'):
            run(args)
        invoke.assert_called_once()
        Path('docs/revision.md').write_text('fixed-example-marker')
        args.staged = False
        self.begin(args)
        run(args)
        # Focus the fresh session without omitting the original change or
        # copying the prior report. Keep non-blocking findings in the receipt.
        target, material = invoke.call_args.args
        self.assertIn(args.goal, material)
        self.assertIn('docs/example.md', material)
        self.assertIn('fixed-example-marker', material)
        self.assertIn(target.read('docs/development/code-review.md').strip(), material)
        self.assertNotIn('prior-report-marker', material)
        state = json.loads((self.store / (target.id + '.state')).read_text())
        self.assertEqual(state['status'], 'passed')
        self.assertEqual(json.loads((self.store / state['report']).read_text('utf8'))['report'], followup)
        self.assertEqual(history.read_bytes(), original)
        self.assertEqual(len(list(self.store.glob('*.json'))), 2)

    @patch('review.invoke')
    def test_linked_worktree_shares_veto_and_lock(self, invoke):
        args = self.candidate()
        tree = git('write-tree').strip()
        store = self.store.resolve()
        linked = Path('.git/linked').resolve()
        git('worktree', 'add', '--detach', '-q', str(linked), 'HEAD')
        git('-C', str(linked), 'read-tree', tree)
        git('-C', str(linked), 'checkout-index', '-a', '-f')
        lock = store / (tree + '.lock')
        lock.mkdir()
        args.staged, args.expected = True, None
        os.chdir(linked)
        with self.assertRaisesRegex(ValueError, 'another review'):
            run(args)
        lock.rmdir()
        inflight = store / f'{self.base.id}-{tree}-interrupted.inflight'
        inflight.touch()
        with self.assertRaisesRegex(ValueError, 'unresolved reviewer'):
            run(args)
        with self.assertRaisesRegex(ValueError, 'unresolved reviewer'):
            self.begin(args)
        inflight.unlink()
        legacy = Path(git('rev-parse', '--git-path', 'pulsebridge-reviews').strip())
        legacy.mkdir()
        old = legacy / f'{self.base.id}-{tree}.json'
        old.write_text(json.dumps({'tree': tree, 'pass': True,
                                   'report': 'Example: REVIEW: CHANGES_REQUESTED\nREVIEW: PASS'}))
        self.begin(args)
        old.write_text(json.dumps({'tree': tree, 'pass': True, 'report': 'REVIEW: CHANGES_REQUESTED'}))
        with self.assertRaisesRegex(ValueError, 'inconsistent review history'):
            self.begin(args)
        old.write_text(json.dumps({'tree': tree, 'pass': False, 'report': 'REVIEW: CHANGES_REQUESTED'}))
        os.chdir(store.parent.parent)
        with self.assertRaisesRegex(ValueError, 'rejected candidate'):
            self.begin(args)
        old.unlink()
        args.staged = False
        self.begin(args)
        invoke.return_value = ('ses_veto', 'P1\nREVIEW: CHANGES_REQUESTED', False)
        with self.assertRaisesRegex(ValueError, 'changes requested'):
            run(args)
        os.chdir(linked)
        args.staged, args.expected = True, None
        with self.assertRaisesRegex(ValueError, 'rejected candidate'):
            run(args)
        args.base = git('rev-parse', 'HEAD').strip()
        with self.assertRaisesRegex(ValueError, 'rejected candidate'):
            self.begin(args)
        invoke.assert_called_once()

    @patch('review.invoke')
    def test_review_cache_tracks_exact_content(self, invoke):
        args = self.candidate()
        invoke.return_value = ('ses_mock', 'Example: `REVIEW: CHANGES_REQUESTED`\nREVIEW: PASS', True)
        run(args)
        args.staged, args.expected = True, None
        run(args)
        invoke.assert_called_once()
        Path('docs/example.md').write_text('new contents')
        git('add', 'docs/example.md')
        invoke.return_value = ('ses_mock2', 'REVIEW: CHANGES_REQUESTED', False)
        with self.assertRaisesRegex(ValueError, 'changes requested'):
            run(args)
        self.assertEqual(invoke.call_count, 2)

    @patch('review.invoke')
    def test_interruptions_cannot_clear_veto(self, invoke):
        args = self.candidate()
        invoke.return_value = ('ses_rejected', 'P1\nREVIEW: CHANGES_REQUESTED', False)
        for i, fault in enumerate(('report', 'state', 'output', 'interruption'), 1):
            Path('docs/example.md').write_text(fault)
            git('add', 'docs/example.md')
            args.staged = False
            self.begin(args)
            def fail_output(*values, **kwargs):
                if values[0] == 'ses_rejected':
                    raise BrokenPipeError()
            errors = {'report': patch('review.persist_report', side_effect=OSError()),
                      'state': patch('review.save_state', side_effect=OSError()),
                      'output': patch('review.print', side_effect=fail_output),
                      'interruption': patch('review.persist_report', side_effect=KeyboardInterrupt())}
            with errors[fault], self.assertRaises((OSError, KeyboardInterrupt)):
                run(args)
            tree = snapshot(True)
            if fault in ('state', 'output'):
                history = next(self.store.glob(f'*-{tree}-*.json'))
                self.assertEqual(json.loads(history.read_text())['verdict'], 'rejected')
            else:
                self.assertTrue(list(self.store.glob(f'*-{tree}-*.inflight')))
            (self.store / (tree + '.state')).unlink()
            with self.assertRaisesRegex(ValueError, 'rejected candidate|unresolved reviewer'):
                self.begin(args)
            args.staged, args.expected = True, None
            with self.assertRaisesRegex(ValueError, 'rejected candidate|unresolved reviewer'):
                run(args)
            self.assertEqual(invoke.call_count, i)

    @patch('review.invoke')
    def test_detect_change_during_tests_or_review(self, invoke):
        args = self.candidate()
        self.change()
        with self.assertRaisesRegex(ValueError, 'during tests'):
            run(args)
        invoke.assert_not_called()
        git('restore', str(self.src))
        def modify(*_):
            self.change()
            return 'ses_mock', 'summary\nREVIEW: PASS', True
        invoke.side_effect = modify
        with self.assertRaisesRegex(ValueError, 'during review'):
            run(args)
        self.assertEqual(json.loads(next(self.store.glob('*.state')).read_text())['status'], 'pending')

    @patch('review.invoke')
    def test_reject_reused_session_and_timeout(self, invoke):
        args = self.candidate()
        invoke.return_value = ('ses_parent', 'summary\nREVIEW: PASS', True)
        with patch.dict(os.environ, OPENCODE_SESSION_ID='ses_parent'):
            with self.assertRaisesRegex(ValueError, 'developer context'):
                run(args)
        with self.assertRaisesRegex(ValueError, 'unresolved reviewer'):
            self.begin(args)
        Path('docs/example.md').write_text('new candidate')
        self.begin(args)
        invoke.side_effect = subprocess.TimeoutExpired('opencode', 1)
        with self.assertRaises(subprocess.TimeoutExpired):
            run(args)
        with self.assertRaisesRegex(ValueError, 'unresolved reviewer'):
            self.begin(args)
        self.assertFalse(list(self.store.glob('*.json')))

    def test_release_record_expires(self):
        package('1.0.0')
        Path('docs/releases/v1.0.0.md').write_text('notes')
        record = Path('docs/reviews/v1.0.0.json')
        record.parent.mkdir(exist_ok=True)
        data = release_record(self.base)
        for reason in ['a        b', 'a\t\t\n\u3000     b', None, 123456789, ['example']]:
            data['ancs']['result'] = reason
            record.write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, 'stale release'):
                audit(Tree(snapshot()), self.base, 'v1.0.0')
        data['ancs']['result'] = '核对订阅顺序及超时说明，未测真机'
        record.write_text(json.dumps(data))
        audit(Tree(snapshot()), self.base, 'v1.0.0')
        with self.doc.open('a') as f:
            f.write('\nUpdated details\n')
        with self.assertRaisesRegex(ValueError, 'stale release'):
            audit(Tree(snapshot()), self.base, 'v1.0.0')

    def test_review_includes_untracked_and_rejects_unexpected(self):
        Path('CLAUDE.md').write_text('include-root-instructions')
        Path('docs/example.md').write_text('include-this-new-file')
        material = review_input(self.base, Tree(snapshot()), '', '')
        self.assertIn('include-this-new-file', material)
        self.assertIn('include-root-instructions', material)
        restricted = Path('docs/secret.json')
        restricted.write_text('{}')
        with self.assertRaisesRegex(ValueError, 'unexpected file'):
            review_input(self.base, Tree(snapshot()), '', '')
        restricted.unlink()
        large = 'x' * 520000 + 'end-of-large-patch'
        Path('docs/example.md').write_text(large)
        material = review_input(self.base, Tree(snapshot()), '', '')
        self.assertIn(large, material)
        self.assertTrue(material.endswith('END OF REVIEW MATERIAL'))
        Path('private.log').write_text('never send')
        with self.assertRaisesRegex(ValueError, 'unexpected file'):
            review_input(self.base, Tree(snapshot()), '', '')

    def test_only_explicit_overflow_without_output_can_split(self):
        error = dict(type='error', sessionID='ses_overflow', error={'name': 'ContextOverflowError'})
        with self.assertRaises(ContextOverflow):
            result(json.dumps(error))
        text = dict(type='text', sessionID='ses_overflow', part={'text': 'REVIEW: CHANGES_REQUESTED'})
        for events in ([text, error], [dict(error, error={'name': 'APIError'})]):
            with self.assertRaisesRegex(ValueError, 'unexpected tool call'):
                result('\n'.join(map(json.dumps, events)))

    @patch('review.invoke')
    def test_model_overflow_preserves_both_batches(self, invoke):
        args = self.candidate()
        Path('docs/second.md').write_text('second-change')
        self.begin(args)
        invoke.side_effect = [ContextOverflow(), ('ses_first', 'first\nREVIEW: PASS', True),
                              ('ses_last', 'last\nREVIEW: PASS', True)]
        run(args)
        full, first, last = [call.args[1] for call in invoke.call_args_list]
        for material in (full, first, last):
            self.assertTrue(material.endswith('END OF REVIEW MATERIAL'))
            self.assertIn(self.base.id, material)
        self.assertIn('+candidate', first)
        self.assertNotIn('+second-change', first)
        self.assertIn('+second-change', last)
        record = json.loads(next(self.store.glob('*.json')).read_text('utf8'))
        self.assertEqual(record['prior_batches'][0]['session'], 'ses_first')
        self.assertEqual(record['session'], 'ses_last')
        validate_batches(record)
        with self.assertRaisesRegex(ValueError, 'inconsistent review batch'):
            validate_batches(dict(record, prior_batches=[]))

    @patch('review.invoke')
    def test_split_stops_and_preserves_veto(self, invoke):
        args = self.candidate()
        Path('docs/second.md').write_text('second-change')
        self.begin(args)
        invoke.side_effect = [ContextOverflow(), ('ses_no', 'P1\nREVIEW: CHANGES_REQUESTED', False)]
        with self.assertRaisesRegex(ValueError, 'changes requested'):
            run(args)
        with self.assertRaisesRegex(ValueError, 'rejected candidate'):
            self.begin(args)
        self.assertEqual(invoke.call_count, 2)

    def test_review_binary_attributes_and_images(self):
        with Path('.gitattributes').open('a') as f:
            f.write('\n*.py binary\n*.png diff\n')
        script = Path('tools/example.py')
        script.write_text('print("script content")')
        Path('docs/example.png').write_bytes(b'\x89PNG\r\n\x1a\nimage-content')
        material = review_input(self.base, Tree(snapshot()), '', '')
        self.assertIn('script content', material)
        self.assertIn('docs/example.png', material)
        self.assertNotIn('image-content', material)
        for bad in (b'\xffbad', b'\x00bad'):
            script.write_bytes(bad)
            with self.assertRaises(ValueError):
                review_input(self.base, Tree(snapshot()), '', '')

    def test_images_in_module_context(self):
        doc = Path(PREFIX + 'ui.md')
        images = ['src/assets/Jade.png', 'src/assets/PulseBridge.ico', 'src/assets/Jade.svg']
        text = doc.read_text('utf8')
        related = parse(text)[0]['related_files']
        doc.write_text(text.replace(json.dumps(related), json.dumps(related + images)), 'utf8')
        tree = Tree(snapshot())
        real_read = tree.read
        def read_text(path):
            self.assertNotIn(path, images)
            return real_read(path)
        with patch.object(tree, 'read', side_effect=read_text):
            for material in (context(tree), review_input(self.base, tree, '', ''),
                             review_input(self.base, tree, '', '', release=True)):
                for path in images:
                    self.assertIn(path, material)
                    self.assertIn(tree.files[path], material)

    def test_file_directory_swaps_never_send_images(self):
        path = Path('docs/example.md')
        path.write_text('plain-file-marker')
        plain = Tree(snapshot())
        path.unlink()
        path.mkdir()
        for suffix in ('svg', 'png', 'ico'):
            (path / ('art.' + suffix)).write_bytes(b'private-image-marker' + (b'' if suffix == 'svg' else b'\xff\0'))
        images = Tree(snapshot())
        for base, target in [(plain, images), (images, plain)]:
            for release in (False, True):
                material = review_input(base, target, '', '', release=release)
                self.assertIn('plain-file-marker', material)
                self.assertNotIn('private-image-marker', material)
                for suffix in ('svg', 'png', 'ico'):
                    name = 'docs/example.md/art.' + suffix
                    self.assertIn(name, material)
                    self.assertIn(images.files[name], material)

    def test_pr_head_and_verdict(self):
        self.change()
        first = snapshot()
        self.change()
        last = snapshot()
        record = f'Review: PASS {self.base.id} {last} abcdefgh'
        validate(record, self.base.id, last)
        for body, base, head in [(record, first, last), (record, self.base.id, first),
                                 (f'Review: PASS {first} {last} abcdefgh', self.base.id, last),
                                 (f'Review: PASS {last} abcdefgh', self.base.id, last),
                                 (record, last, last), (record+'\n'+record, self.base.id, last)]:
            with self.assertRaises(ValueError):
                validate(body, base, head)
        def event(text):
            return json.dumps(dict(type='text', sessionID='ses_test', part={'text': text}))
        self.assertTrue(result(event('summary\nREVIEW: PASS'))[2])
        self.assertFalse(result(event('REVIEW: INCOMPLETE\nREVIEW: PASS'))[2])
        self.assertFalse(result(event('REVIEW: CHANGES_REQUESTED'))[2])
        self.assertEqual(verdict('quoted REVIEW: CHANGES_REQUESTED\nREVIEW: PASS'), 'passed')
        self.assertEqual(verdict('REVIEW: CHANGES_REQUESTED\nREVIEW: PASS'), 'rejected')
        self.assertEqual(verdict('summary only'), 'incomplete')
        self.assertEqual(verdict('REVIEW: PASS\nREVIEW: PASS'), 'incomplete')
        with self.assertRaises(ValueError):
            result('')

    @unittest.skipUnless(shutil.which('powershell'), 'Windows PowerShell Full entry point')
    def test_full_and_hook_offline(self):
        # Replace only the external CLI executable in the throwaway copy. Exercise
        # the real argument handling, stdin, JSON parser, exit codes and Git hooks.
        Path('tools/test_workflow.py').write_text('''import unittest, os
class Offline(unittest.TestCase):
    def test_fixture(self):
        self.assertNotEqual(os.environ.get("FIXTURE"), "test-error")
''')
        Path('tools/fake_cli.py').write_text('''import json, os, sys
from pathlib import Path
root = Path(__file__).resolve().parents[1]
assert root not in Path.cwd().parents and root != Path.cwd()
assert not (Path.cwd() / 'AGENTS.md').exists()
if sys.argv[1:3] == ['api', 'debug.location.evict']:
    sys.exit(0)
if sys.argv[1:3] == ['api', 'agent.list']:
    system = Path('.opencode/agents/reviewer.md').read_text('utf8').split('---')[-1].strip()
    agent = dict(id='reviewer', mode='all', system=system,
                 permissions=[dict(action='*', resource='*', effect='deny')])
    print(json.dumps(dict(location=dict(directory=os.getcwd()), data=[agent])))
else:
    assert sys.argv[1:6] == ['run','--agent','reviewer','--format','json']
    prompt = sys.stdin.buffer.read().decode('utf8')
    assert prompt.endswith('END OF REVIEW MATERIAL') and 'ignored-marker' not in prompt
    assert 'workspace-marker' not in prompt
    with (root / '.git/model-calls').open('a') as calls:
        calls.write('x')
    if os.environ['FIXTURE'] == 'model-error':
        sys.exit(7)
    verdict = 'CHANGES_REQUESTED' if os.environ['FIXTURE'] == 'reject' else 'PASS'
    print(json.dumps(dict(type='text', sessionID='ses_fixture_12345678',
                          part=dict(text='summary\\nREVIEW: ' + verdict))))
''')
        cli = Path('tools/review.py')
        source = cli.read_text('utf8')
        self.assertEqual(source.count("'opencode',"), 2)
        cli.write_text(source.replace("'opencode',", "sys.executable, str(ROOT / 'tools/fake_cli.py'),"), 'utf8')
        Path('AGENTS.md').write_text('workspace-marker')
        git('add', 'tools', 'AGENTS.md')
        self.base = Tree(git('write-tree').strip())
        root = self.seed()
        git('config', 'pulsebridge.autoReview', 'true')
        with Path('.git/info/exclude').open('a') as f:
            f.write('\ndocs/local.md\n__pycache__/\n')
        Path('docs/local.md').write_text('ignored-marker')
        calls = Path('.git/model-calls')
        def full(case='ok', base='HEAD', success=False, tag=''):
            cmd = ['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-Command',
                   'function cargo { $global:LASTEXITCODE = 0 }\n'
                   '& ./tools/verify.ps1 -Goal "offline test" -Base $env:TEST_BASE'
                   + (' -Mode Release -Tag $env:TEST_TAG' if tag else '')]
            p = subprocess.run(cmd, env=dict(os.environ, FIXTURE=case, TEST_BASE=base, TEST_TAG=tag), capture_output=True)
            self.assertEqual(p.returncode == 0, success, (p.stdout, p.stderr))
            self.assertEqual(b'Review: PASS ' in p.stdout, success)
            return p.stdout if success else p.stderr

        def hook(message, success=False, case='ok'):
            p = subprocess.run(['git','hook','run','pre-commit'], capture_output=True,
                               env=dict(os.environ, FIXTURE=case))
            self.assertEqual(p.returncode == 0, success, p.stderr)
            self.assertIn(message, p.stdout + p.stderr)

        self.assertIn(b'NOT REVIEWED', full())
        self.assertIn(b'NOT REVIEWED', full(base=root))
        self.assertFalse(calls.exists())
        doc = Path('docs/example.md')
        doc.write_text('visible document change')
        git('update-index', '--assume-unchanged', str(self.src))
        self.change()
        before = Path('.git/index').read_bytes()
        self.assertIn(b'assume-unchanged', full())
        self.assertEqual(Path('.git/index').read_bytes(), before)
        self.assertTrue(git('ls-files', '-v', str(self.src)).startswith('h '))
        self.assertFalse(calls.exists())
        git('update-index', '--no-assume-unchanged', str(self.src))
        git('restore', str(self.src))
        before = self.same_tick_edit()
        self.assertIn(b'stale digest', full())
        self.assertFalse(calls.exists())
        self.assertEqual(Path('.git/index').read_bytes(), before)
        self.src.unlink()
        git('restore', str(self.src))
        doc.write_text('one')
        git('add', str(doc))
        doc.write_text('partial')
        hook(b'staged and worktree differ')
        doc.write_text('one')
        self.assertIn(b'changes requested', full('reject'))
        hook(b'rejected candidate')
        self.assertIn(b'rejected candidate', full())
        self.assertEqual(calls.read_text(), 'x')
        doc.write_text('two')
        git('add', str(doc))
        self.assertIn(b'OpenCode exited 7', full('model-error'))
        hook(b'unresolved reviewer')
        self.assertIn(b'unresolved reviewer', full())
        doc.write_text('two recovered')
        git('add', str(doc))
        full(success=True)
        hook(b'Review cached', True)
        self.assertIn(b'python failed', full('test-error'))
        hook(b'verification incomplete')
        self.assertEqual(calls.read_text(), 'xxx')
        full(success=True)
        # Simulate a two-commit PR and feed the actual output to the CI checker.
        def commit(parent):
            tree = git('write-tree').strip()
            sha = git('-c','user.name=Test','-c','user.email=test@example.invalid',
                      'commit-tree',tree,'-p',parent,'-m','fixture').strip()
            git('update-ref','HEAD',sha)
            return sha
        first = commit(root)
        self.assertIn(b'NOT REVIEWED', full())
        doc.write_text('three')
        git('add', str(doc))
        last_only = full(success=True)
        last = commit(first)
        complete = full(base=root, success=True)
        event = Path('.git/event.json')
        for report, base, ok in [(last_only, root, False), (complete, root, True), (complete, first, False)]:
            line = next(s for s in report.decode('utf8').splitlines() if s.startswith('Review: PASS '))
            event.write_text(json.dumps(dict(pull_request=dict(body=line, base=dict(sha=base), head=dict(sha=last)))))
            p = subprocess.run([sys.executable, 'tools/check_record.py'], capture_output=True,
                               env=dict(os.environ, GITHUB_EVENT_PATH=str(event)))
            self.assertEqual(p.returncode == 0, ok, p.stderr)
        self.assertEqual(calls.read_text(), 'xxxxxx')
        doc.write_text('first hook attempt')
        git('add', str(doc))
        hook(b'changes requested', case='reject')
        state = self.store / (snapshot(True) + '.state')
        saved = json.loads(state.read_text())
        self.assertEqual(saved['status'], 'rejected')
        history = self.store / saved['report']
        original = history.read_bytes()
        self.assertEqual(json.loads(original)['mode'], 'review-only')
        for interrupted in (None, 'pending'):
            if interrupted:
                state.write_text(json.dumps({'status': interrupted}))
            else:
                state.unlink()
            hook(b'rejected candidate')
            self.assertIn(b'rejected candidate', full(base=root))
        self.assertEqual(history.read_bytes(), original)
        self.assertEqual(calls.read_text(), 'xxxxxxx')
        doc.write_text('hook model unavailable')
        git('add', str(doc))
        hook(b'OpenCode exited 7', case='model-error')
        hook(b'unresolved reviewer')
        self.assertEqual(calls.read_text(), 'xxxxxxxx')

        # Exercise the same PowerShell entry with committed release candidates.
        git('restore', '--staged', '--worktree', str(doc))
        def release(tag='v1.0.0', base='v0.1.0', **kw):
            return full(base=base, tag=tag, **kw)
        def commit_package(number, parent):
            package(number)
            git('add', 'Cargo.toml')
            return commit(parent)
        # Explicitly seed a pre-existing release in the fixture, then construct
        # the missing-record case regardless of the checkout's real history.
        notes = Path('docs/releases/v1.0.0.md')
        record = Path('docs/reviews/v1.0.0.json')
        record.parent.mkdir(exist_ok=True)
        notes.write_text('existing notes')
        record.write_text(json.dumps(release_record(self.base)))
        git('add', str(notes), str(record))
        baseline = commit_package('0.1.0', last)
        git('tag', 'v0.1.0', baseline)
        parent = commit(baseline)
        self.assertIn(b'empty release range', release(tag='v0.1.0'))
        doc.write_text('changed release content')
        git('add', str(doc))
        parent = commit_package('0.1.0', parent)
        self.assertIn(b'must advance', release(tag='v0.1.0'))
        parent = commit_package('1.0.0', parent)
        self.assertIn(b'previous reachable', release(base='v0.0.1'))
        notes.write_text('release notes')
        self.assertIn(b'clean tree', release())
        record.unlink()
        git('add', str(notes), str(record))
        parent = commit(parent)
        self.assertIn(b'docs/reviews/v1.0.0.json', release())
        record.write_text(json.dumps(release_record(self.base)))
        git('add', str(record))
        parent = commit(parent)
        self.assertEqual(calls.read_text(), 'xxxxxxxx')
        release(success=True)
        self.assertIn(b'OpenCode exited 7', release(case='model-error'))
        self.assertEqual(calls.read_text(), 'xxxxxxxxxx')
        self.assertEqual(git('tag').strip(), 'v0.1.0')
        self.assertFalse(Path('dist').exists())
