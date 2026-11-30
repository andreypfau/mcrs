# mcrs docs site

Documentation for people, built with Astro and Starlight. Published at `/docs/` next to the landing page in `site/`.

## Run locally

```sh
cd docs-site
npm install
npm run dev
```

Open http://localhost:4321/docs/. `npm run build` writes the static site to `docs-site/dist`, the same command CI runs.

## Layout

- `src/content/docs/en/<group>/<slug>.mdx` - English pages (main language). Groups: start, plugins, concepts, crates, server, client, reference, contributing, project.
- `src/content/docs/ru/` - Russian pages at the same paths.
- `src/components/` - Status, StatusRows, News, Example (cuts code by text anchors with `src/lib/anchor.mjs`), Demo.
- `src/data/status.yml` - data for the StatusRows component.
- `src/data/issues.yml` - the issue registry: the state of every issue the site shows and, for every issue in a page `tracking`, its `title`. The footer lists the `tracking` of a page as "Related open issues": the number as a link, the state badge when it is not `works`, and the title.
- `src/data/news.yml` - frozen bilingual entries for `News`, with ranges, highlights, breaking changes and every merged pull request. An entry is not edited after it is written; a later change is an item in a newer entry. Only a statement that was wrong when written may be fixed, with `corrected` set to the correction date.
- `scripts/news-range.mjs FROM TO` - prints measured news counts and the complete pull request list as YAML using Git and `gh`; it is not part of the build.
- `src/data/facts.yml` and `src/lib/facts.mjs` - counts and the snapshot id that several pages repeat, read with `fact('id')` in MDX and `{id}` in status.yml. `docs_commit` and `docs_commit_date` there feed the docs date banner on the home page (`src/components/DocsFreshness.astro`), which also counts the commits of main after it through the GitHub API.
- `src/content.config.ts` - frontmatter schema. A wrong field breaks the build.
- `src/lib/meta.ts` - `pageMeta`: the page metadata for the banner and the footer. A Russian page takes it from its English pair and fails the build if it sets one of the inherited fields.
- `scripts/check-sources.mjs` - warns about pages whose `sources` changed in a PR. It never fails the build. Run `npm run check-sources` locally. With `--stale` it prints a Markdown report of English pages whose `sources` changed since `verified.commit`, Russian pages that lag behind English, and missing `sources` paths. The `docs` workflow runs it every Monday.
- `scripts/check-issues.mjs` - lists entries in `src/data/issues.yml` whose state disagrees with GitHub. It runs in the weekly `stale` job and needs `gh`.
- `scripts/lib/pages.mjs` - loads the pages and computes those reports. `npm test` also fails on a `sources` path that does not exist.

The sidebar is built from the directories. `sidebar.order` in the frontmatter sets the order inside a group.

`project/news` shows only the latest documentation update, `project/news-archive` keeps every earlier update in a collapsible date range, and `project/breaking` collects breaking changes since a tag. `<News id="..." />` renders an entry; `<News kind="breaking" since="v0.5.8" />` renders that collected list. Its compact references hide the state word for `works`; other states use the existing Status badge.

## Writing rules

Read [Writing docs](/docs/en/contributing/docs/) (source: `src/content/docs/en/contributing/docs.mdx`).

## Docs in the same PR

A change that alters behavior described on a page updates that page in the same PR. When a file listed in a page's `sources` changes, the `docs` workflow adds a warning on that page. Update the page and its `verified` block, or explain in the PR why no change is needed.

## Updating the docs

The skill `.agents/skills/mcrs-update-docs/SKILL.md` brings the site up to date with main in one run, for any coding agent that reads skills.

## CI

- `.github/workflows/docs.yml` - type check, build and source check on every pull request.
- `.github/workflows/pages.yml` - on main, builds `site/` and `docs-site/` and deploys one artifact (`site/` at the root, the docs under `docs/`).
