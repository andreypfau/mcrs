import { test } from 'node:test';
import assert from 'node:assert/strict';
import { newsRange } from './news-range.mjs';

function commands(prs) {
  const calls = [];
  const run = (program, args) => {
    calls.push([program, args]);
    if (program === 'gh') return JSON.stringify(prs);
    if (args[0] === 'rev-parse') return args.at(-1).startsWith('FROM') ? 'aaaaaaa' : 'ccccccc';
    if (args[0] === 'merge-base') return '';
    if (args[0] === 'show') return '2026-11-23';
    if (args.includes('--count')) return '3';
    if (args[0] === 'rev-list') return 'ccccccc\nbbbbbbb\naaaaaab\n';
    throw new Error(`Unexpected command: ${program} ${args}`);
  };
  return { calls, run };
}

test('news range counts only merge commits in the range and preserves PR titles verbatim', () => {
  const pr = (number, oid, login) => ({ number, title: 'fix: keep "title": <raw> `code`', mergeCommit: oid && { oid }, author: { login } });
  const { calls, run } = commands([pr(4, 'ccccccc', 'alice'), pr(3, 'bbbbbbb', 'alice'), pr(2, 'aaaaaab', 'bob'), pr(1, 'aaaaaaa', 'outside'), pr(5, null, 'outside')]);
  assert.deepEqual(newsRange('FROM', 'TO', run), {
    commits: 3, prs: 3, authors: 2, all: [4, 3, 2].map((number) => ({ pr: number, title: 'fix: keep "title": <raw> `code`' })),
  });
  assert.deepEqual(calls.find(([program]) => program === 'gh'), ['gh', ['pr', 'list', '-R', 'PfauLabs/mcrs', '--state', 'merged', '--base', 'main', '--search', 'merged:>=2026-11-23', '--limit', '1000', '--json', 'number,title,author,mergeCommit']]);
});

test('news range rejects invalid revisions, unavailable history and truncated GitHub lists', () => {
  assert.throws(() => newsRange('--all', 'TO', () => { throw new Error('must not run'); }), /two commit hashes/);
  assert.throws(() => newsRange('FROM', 'TO', () => { throw new Error('unknown revision'); }), /git rev-parse.*unknown revision/);
  assert.throws(() => newsRange('FROM', 'TO', () => 'aaaaaaa'), /same commit/);
  const { run } = commands([]);
  assert.throws(() => newsRange('FROM', 'TO', (program, args) => {
    if (args[0] === 'merge-base') throw new Error('no ancestor');
    return run(program, args);
  }), /ancestor of TO/);
  assert.throws(() => newsRange('FROM', 'TO', commands(Array(1000).fill({})).run), /truncated list/);
});
