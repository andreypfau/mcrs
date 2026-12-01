import { z } from 'astro/zod';

export const newsBaseline = { tag: 'v0.5.8', commit: 'bf147fb2c' };

const date = z.iso.date();
const number = z.number().int().positive();
const count = z.number().int().nonnegative();
const commit = z.string().regex(/^[a-f0-9]{7,12}$/i);
const text = z.string().trim().min(1)
  .refine((s) => s.split(/\s+/u).length <= 40, 'News item text must have at most 40 words')
  .refine((s) => !/(?:#\s*\d+|(?<![\p{L}\p{N}_])(?:PRs?|issues?|pull requests?|тикет[а-я]*|задач[а-я]*)(?:\s+|\s*[:№]\s*)\d+)/iu.test(s), 'Put issue and PR numbers in prs or issues');

export const newsItemSchema = z.object({
  en: text,
  ru: text,
  prs: z.array(number),
  issues: z.array(number),
  states: z.record(z.string().regex(/^[1-9]\d*$/), z.enum(['partial', 'wip'])).optional(),
}).refine((item) => Object.keys(item.states ?? {}).every((n) => item.prs.includes(Number(n))), 'Every states key must name a PR in prs');

export const newsSchema = z.object({
  id: z.string().regex(/^\d{4}-\d{2}-\d{2}(?:-[a-z0-9]+(?:-[a-z0-9]+)*)?$/),
  from: commit,
  to: commit,
  date,
  from_date: date,
  commits: count,
  prs: count,
  authors: count,
  tag: z.string().min(1).optional(),
  summary: z.object({ en: z.string().min(1), ru: z.string().min(1) }).optional(),
  highlights: z.array(newsItemSchema).max(30),
  breaking: z.array(newsItemSchema),
  all: z.array(z.object({ pr: number, title: z.string().min(1) })),
  corrected: date.optional(),
}).refine((entry) => entry.id === entry.date || entry.id.startsWith(`${entry.date}-`), 'News id must start with its date')
  .refine((entry) => entry.from_date <= entry.date, 'from_date must not be after date')
  .refine((entry) => entry.prs === entry.all.length, 'prs must equal the length of all')
  .refine((entry) => new Set(entry.all.map((pr) => pr.pr)).size === entry.all.length, 'all must not contain duplicate PRs');

export type NewsEntry = z.infer<typeof newsSchema>;

export function newestFirst(entries: NewsEntry[]): NewsEntry[] {
  if (entries.length === 0) return [];
  const byTo = new Map(entries.map((entry) => [entry.to, entry]));
  const from = new Set(entries.map((entry) => entry.from));
  const heads = entries.filter((entry) => !from.has(entry.to));
  if (heads.length !== 1 || byTo.size !== entries.length) throw new Error('News: entries must form one continuous commit range');
  const ordered: NewsEntry[] = [];
  let entry: NewsEntry | undefined = heads[0];
  while (entry && !ordered.includes(entry)) {
    ordered.push(entry);
    entry = byTo.get(entry.from);
  }
  if (ordered.length !== entries.length) throw new Error('News: entries must form one continuous commit range');
  return ordered;
}

export function breakingSince(entries: NewsEntry[], tag: string): NewsEntry[] {
  const ordered = newestFirst(entries);
  const tagged = ordered.filter((entry) => entry.tag === tag);
  if (tagged.length > 1) throw new Error(`News: tag "${tag}" appears more than once`);
  if (tagged.length === 1) return ordered.slice(0, ordered.indexOf(tagged[0]));
  if (tag === newsBaseline.tag && ordered.at(-1)?.from === newsBaseline.commit) return ordered;
  throw new Error(`News: unknown tag "${tag}" in news.yml`);
}

export function inlineCode(text: string) {
  return text.split(/(`[^`]+`)/g).filter(Boolean).map((part) => ({
    code: part.length > 2 && part.startsWith('`') && part.endsWith('`'),
    text: part.length > 2 && part.startsWith('`') && part.endsWith('`') ? part.slice(1, -1) : part,
  }));
}
