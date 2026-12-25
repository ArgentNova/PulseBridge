"""Validate a PR declaration. This cannot authenticate an external review."""
import json
import os
from pathlib import Path
import re

from check_docs import Tree


def validate(body, base, tree):
    lines = re.findall(r'^Review: (.*)$', body.replace('\r', ''), re.M)
    if base == tree:
        raise ValueError('Empty PR range')
    if len(lines) != 1 or not re.fullmatch(f'PASS {base} {tree} ' + r'[A-Za-z0-9_-]{8,100}', lines[0]):
        raise ValueError(f'Expected one line: Review: PASS {base} {tree} <review-reference>')


if __name__ == '__main__':
    payload = json.loads(Path(os.environ['GITHUB_EVENT_PATH']).read_text('utf8'))
    pr = payload['pull_request']
    validate(pr['body'] or '', Tree(pr['base']['sha']).id, Tree(pr['head']['sha']).id)
    print('PR declaration matches base and head trees. Verify the report during review.')
