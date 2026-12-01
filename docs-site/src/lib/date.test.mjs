import { test } from 'node:test';
import assert from 'node:assert/strict';
import { formatDate } from './date.ts';

test('dates use Russian numeric order while preserving English ISO dates', () => {
  for (const value of ['2026-01-09', new Date('2026-01-09T23:00:00Z')]) {
    assert.equal(formatDate(value, 'ru'), '09.01.2026');
    assert.equal(formatDate(value, 'en'), '2026-01-09');
  }
});
