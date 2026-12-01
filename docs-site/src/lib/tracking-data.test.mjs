import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { parse } from 'yaml';
import { readFrontmatter } from '../../scripts/lib/frontmatter.mjs';

const docs = new URL('../content/docs/en/', import.meta.url).pathname;
const registry = parse(readFileSync(new URL('../data/issues.yml', import.meta.url), 'utf8'));

test('every tracked issue is in the registry with a title', () => {
  for (const e of readdirSync(docs, { recursive: true, withFileTypes: true })) {
    if (!e.isFile() || !e.name.endsWith('.mdx')) continue;
    const file = join(e.parentPath, e.name);
    for (const n of readFrontmatter(readFileSync(file, 'utf8')).tracking ?? []) {
      assert.ok(registry[n]?.title, `${file}: issue #${n} needs a title in issues.yml`);
    }
  }
});
