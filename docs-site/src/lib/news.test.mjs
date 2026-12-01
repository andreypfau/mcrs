import { test } from 'node:test';
import assert from 'node:assert/strict';
import { breakingSince, inlineCode, newestFirst, newsBaseline, newsSchema } from './news.ts';

const item = { en: 'Use `Count::MAX` with 99 items.', ru: 'Используйте `Count::MAX` для 99 предметов.', prs: [12], issues: [34] };
const entry = {
  id: '2026-11-29', from: newsBaseline.commit, to: '1cf84286c', date: '2026-11-29', from_date: '2026-10-14',
  commits: 58, prs: 1, authors: 1, highlights: [item], breaking: [], all: [{ pr: 12, title: 'fix: preserve <literal> `title`' }],
};

test('news schema accepts bilingual data, numeric API values and optional PR states', () => {
  const data = { ...entry, highlights: [{ ...item, states: { 12: 'partial' } }], summary: { en: 'Catch-up.', ru: 'Прежние изменения.' }, corrected: '2026-11-30' };
  assert.deepEqual(newsSchema.parse(data), data);
  assert.equal(newsSchema.parse({ ...entry, id: `${entry.id}-second` }).id, '2026-11-29-second');
});

test('news schema rejects entries that would render misleading or incomplete news', () => {
  const changes = [
    { highlights: [{ ...item, ru: undefined }] },
    { highlights: [{ ...item, en: Array(41).fill('word').join(' ') }] },
    ...['See #12.', 'See PR 12.', 'See issue 34.', 'Смотрите тикет 34.', 'Смотрите задачу 34.'].map((en) => ({ highlights: [{ ...item, en }] })),
    { highlights: [{ ...item, states: { 12: 'works' } }] },
    { highlights: [{ ...item, states: { 99: 'wip' } }] },
    { highlights: Array(31).fill(item) },
    { date: new Date('2026-11-29') },
    { date: '2026-02-30' },
    { id: '2026-11-28' },
    { from_date: '2026-11-30' },
    { commits: -1 },
    { authors: 0.5 },
    { prs: 2 },
    { prs: 2, all: [entry.all[0], entry.all[0]] },
  ];
  for (const change of changes) assert.equal(newsSchema.safeParse({ ...entry, ...change }).success, false, JSON.stringify(change));
  assert.equal(newsSchema.parse({ ...entry, highlights: Array(30).fill({ ...item, en: Array(40).fill('word').join(' ') }) }).highlights.length, 30);
  assert.equal(newsSchema.parse({ ...entry, breaking: Array(31).fill(item) }).breaking.length, 31);
});

test('breaking ranges use tag boundaries and the known initial tag, newest first', () => {
  const older = { ...entry, to: '9eac02a81', date: '2026-11-23', id: '2026-11-23' };
  const newer = { ...entry, from: older.to };
  assert.deepEqual(newestFirst([older, newer]), [newer, older]);
  assert.deepEqual(breakingSince([older, newer], 'v0.5.8'), [newer, older]);
  assert.deepEqual(breakingSince([{ ...older, tag: 'v0.6.0' }, newer], 'v0.6.0'), [newer]);
  assert.deepEqual(breakingSince([{ ...newer, tag: 'v0.6.0' }, older], 'v0.6.0'), []);
  assert.throws(() => breakingSince([newer, older], 'missing'), /unknown tag "missing"/);
  assert.throws(() => breakingSince([newer], 'v0.5.8'), /unknown tag/);
  assert.throws(() => newestFirst([entry, { ...newer, from: 'aaaaaaa', to: 'bbbbbbb' }]), /continuous commit range/);
  assert.throws(() => breakingSince([{ ...newer, tag: 'v0.6.0' }, { ...older, tag: 'v0.6.0' }], 'v0.6.0'), /more than once/);
});

test('inline code tokenization keeps HTML as text and unmatched backticks literal', () => {
  assert.deepEqual(inlineCode('Use `<img src=x>` & <script>x</script>, then `Count::MAX`.'), [
    { code: false, text: 'Use ' }, { code: true, text: '<img src=x>' },
    { code: false, text: ' & <script>x</script>, then ' }, { code: true, text: 'Count::MAX' }, { code: false, text: '.' },
  ]);
  assert.deepEqual(inlineCode('An unmatched ` stays.'), [{ code: false, text: 'An unmatched ` stays.' }]);
  assert.deepEqual(inlineCode('`'), [{ code: false, text: '`' }]);
});
