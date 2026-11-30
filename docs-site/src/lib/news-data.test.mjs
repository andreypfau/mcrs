import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { parse } from 'yaml';
import { newsBaseline, newsSchema } from './news.ts';
import { body } from '../../scripts/lib/frontmatter.mjs';

const load = () => parse(readFileSync(new URL('../data/news.yml', import.meta.url), 'utf8'));
const git = (...args) => execFileSync('git', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();

function historyAvailable(t) {
  try {
    if (git('rev-parse', '--is-shallow-repository') === 'true') {
      t.skip('News history checks need a complete checkout; this checkout is shallow');
      return false;
    }
    return true;
  } catch {
    t.skip('Git history is unavailable in this checkout');
    return false;
  }
}

test('news data obeys the bilingual schema and ranges form a newest-first chain', () => {
  const entries = load();
  assert.ok(Array.isArray(entries) && entries.length > 0, 'news.yml must contain entries');
  assert.equal(new Set(entries.map((entry) => entry.id)).size, entries.length, 'News ids must be unique');
  for (const [index, entry] of entries.entries()) {
    newsSchema.parse(entry);
    if (index + 1 < entries.length) assert.equal(entry.from, entries[index + 1].to, `${entry.id}: from must equal the older entry to`);
  }
  assert.equal(entries.at(-1).from, newsBaseline.commit);
});

test('news commit dates and counts agree with Git history', (t) => {
  if (!historyAvailable(t)) return;
  for (const entry of load()) {
    for (const [commit, date] of [[entry.from, entry.from_date], [entry.to, entry.date]]) {
      assert.equal(git('show', '-s', '--format=%cs', commit), date, `${entry.id}: date of ${commit}`);
    }
    git('merge-base', '--is-ancestor', entry.from, entry.to);
    assert.equal(Number(git('rev-list', '--count', `${entry.from}..${entry.to}`)), entry.commits, `${entry.id}: commit count`);
    if (entry.tag) assert.equal(git('rev-parse', `${entry.tag}^{commit}`), git('rev-parse', `${entry.to}^{commit}`), `${entry.id}: tag must mark to`);
  }
});

test('the oldest news range starts at its initial tag commit', (t) => {
  if (!historyAvailable(t)) return;
  let tagCommit;
  try {
    tagCommit = git('rev-parse', '--verify', `${newsBaseline.tag}^{commit}`);
  } catch {
    t.skip(`Tag ${newsBaseline.tag} is unavailable in this checkout`);
    return;
  }
  assert.equal(git('rev-parse', `${load().at(-1).from}^{commit}`), tagCommit);
});

test('every news id appears once under a news heading or archive summary in both languages', () => {
  const ids = load().map((entry) => entry.id).sort();
  for (const locale of ['en', 'ru']) {
    const rendered = [];
    for (const page of ['news', 'news-archive']) {
      const text = body(readFileSync(new URL(`../content/docs/${locale}/project/${page}.mdx`, import.meta.url), 'utf8')).replace(/```[\s\S]*?```/g, '');
      for (const match of text.matchAll(/<News\s+id\s*=\s*["']([^"']+)["']\s*\/>/g)) {
        const previous = text.slice(0, match.index).trimEnd().split('\n').at(-1);
        assert.match(previous, page === 'news' ? /^###\s+\S/ : /^<summary>[^<]+<\/summary>$/, `${locale}/${page}: ${match[1]} needs a date heading or collapsible summary`);
        rendered.push(match[1]);
      }
    }
    assert.deepEqual(rendered.sort(), ids, `${locale}: each entry belongs on exactly one news page`);
  }
});
