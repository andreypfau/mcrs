import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';
import { stringify } from 'yaml';

export function newsRange(from, to, run = execFileSync) {
  if (![from, to].every((revision) => typeof revision === 'string' && /^[a-z0-9][a-z0-9._/-]*$/i.test(revision))) {
    throw new Error('Pass two commit hashes, tags or branch names: news-range.mjs FROM TO');
  }
  const command = (program, args) => {
    try {
      return run(program, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 16 * 1024 * 1024 }).trim();
    } catch (error) {
      throw new Error(`${program} ${args.join(' ')} failed: ${String(error.stderr ?? error.message).trim()}`);
    }
  };
  const fromCommit = command('git', ['rev-parse', '--verify', `${from}^{commit}`]);
  const toCommit = command('git', ['rev-parse', '--verify', `${to}^{commit}`]);
  if (fromCommit === toCommit) throw new Error('FROM and TO are the same commit; there is no news range');
  try {
    command('git', ['merge-base', '--is-ancestor', fromCommit, toCommit]);
  } catch {
    throw new Error('FROM must be an ancestor of TO; check the revisions and fetch their history');
  }
  const range = `${fromCommit}..${toCommit}`;
  const commits = Number(command('git', ['rev-list', '--count', range]));
  const included = new Set(command('git', ['rev-list', range]).split('\n').filter(Boolean));
  const date = command('git', ['show', '-s', '--format=%cs', fromCommit]);
  const prs = JSON.parse(command('gh', ['pr', 'list', '-R', 'PfauLabs/mcrs', '--state', 'merged', '--base', 'main', '--search', `merged:>=${date}`, '--limit', '1000', '--json', 'number,title,author,mergeCommit']));
  if (!Array.isArray(prs)) throw new Error('gh did not return a pull request list');
  if (prs.length >= 1000) throw new Error('gh returned 1000 PRs; split the range to avoid a truncated list');
  const kept = prs.filter((pr) => included.has(pr.mergeCommit?.oid));
  if (kept.some((pr) => !Number.isInteger(pr.number) || pr.number < 1 || typeof pr.title !== 'string' || !pr.author?.login)) {
    throw new Error('A merged PR is missing its number, title or author; check the GitHub response');
  }
  return {
    commits,
    prs: kept.length,
    authors: new Set(kept.map((pr) => pr.author.login)).size,
    all: kept.map((pr) => ({ pr: pr.number, title: pr.title })),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    if (process.argv.length !== 4) throw new Error('Usage: node docs-site/scripts/news-range.mjs FROM TO');
    process.stdout.write(stringify(newsRange(process.argv[2], process.argv[3]), { lineWidth: 0 }));
  } catch (error) {
    console.error(`news-range: ${error.message}`);
    process.exitCode = 1;
  }
}
