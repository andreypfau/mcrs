---
name: mcrs-update-docs
description: Update the docs site docs-site/ of mcrs with what was merged into main since the last check - pages, status rows, the issue registry, the news, then a pass that removes signs of AI writing from the changed text. Load when someone asks to update the docs. Triggers - update the docs, refresh the docs, docs update, /mcrs-update-docs, обновить документацию, обнови доки.
---

# Update the mcrs docs

You update the site `docs-site/` with what was merged into `origin/main` since the last check. Nobody will re-read your edits line by line, so the rule is one: each thing is written in the one way `contributing/docs.mdx` gives, and everything you are not sure of goes into the report, not into the text.

Before you start, read `docs-site/src/content/docs/en/contributing/docs.mdx` and `docs-site/README.md`. They are the contract of the site. If the contract and this file disagree on the syntax of a component, trust the code of the component in `docs-site/src/components/` and name the disagreement in the report.

## Limits

- You edit `docs-site/` only. Do not touch `docs/`, the root `README.md` or the code of the crates. Do not add comments to code for the docs (`AGENTS.md`: "No comments outside `examples/`"). The code fragment of an `Example` is set by the props of the component; see them in `docs-site/src/components/Example.astro`.
- Create a new page or section only by the procedure of step 4: an analyst agent, then the explicit consent of the user. Without these two steps you do not create, delete, rename or move pages, and you do not move text between them.
- Do not push and do not open a pull request. Commit to the working branch.
- Do not invent. Every statement has a source: a file in the repository, an issue, a pull request. No source, no statement.
- One run handles every change from the base to `origin/main`. If more than 15 pages are affected, show the list first and ask whether to go on.

## Step 0. Fetch the guide on AI writing

The guide "Signs of AI writing" of Wikipedia changes almost every day, so fetch a fresh copy at the start of every run. Use the raw wikitext, it has no HTML noise:

```bash
GUIDE=$(mktemp -t signs-of-ai-writing).txt
curl -sfL -A "mcrs-update-docs" "https://en.wikipedia.org/w/index.php?title=Wikipedia:Signs_of_AI_writing&action=raw" -o "$GUIDE"
wc -c "$GUIDE"     # a few bytes means the fetch failed
```

Step 9 uses this file. If the fetch fails, say so in the report and run step 9 with the rules of step 7 only. Do not use a copy from an earlier run.

## Step 1. Sync

```bash
git fetch origin
git status --short          # the tree must be clean; if not, stop and ask
git ls-tree -d --name-only origin/main docs-site
```

- If `docs-site` is in `origin/main`, create the branch `docs/update-YYYY-MM-DD` from `origin/main`.
- If it is not (the docs still live in their own branch), stay in the current branch and run `git merge origin/main`. Do not rebase. On a conflict, stop and show it.
- Do not check out `main`. Another worktree can hold it.

Then `cd docs-site && npm ci`, and record where the run starts: `RUN_START=$(git rev-parse HEAD)`. Step 9 needs it.

## Step 2. Base and difference

The base is the oldest `verified.commit` among the pages in `docs-site/src/content/docs/en/`.

```bash
BASE=<the oldest verified.commit>
git log --oneline $BASE..origin/main | wc -l
git diff --name-status -M $BASE..origin/main -- . ':!docs-site'      # what changed, with renames
node docs-site/scripts/check-sources.mjs $(git diff --name-only $BASE..origin/main -- . ':!docs-site')
node docs-site/scripts/check-sources.mjs --stale                     # pages whose sources changed since their own verified.commit
node docs-site/scripts/check-issues.mjs                              # registry states that GitHub disagrees with
DATE=$(git show -s --format=%cs $BASE)
gh pr list -R andreypfau/mcrs --state merged --search "merged:>=$DATE" --limit 300 --json number,title,labels,closingIssuesReferences
gh issue list -R andreypfau/mcrs --state closed --search "closed:>=$DATE" --limit 300 --json number,title,labels,stateReason
gh issue list -R andreypfau/mcrs --state open --search "created:>=$DATE" --limit 300 --json number,title,labels
git tag --sort=-creatordate | head -5
```

Make a work list from this. It holds:

1. A page with a changed file in `sources` (named by `check-sources`).
2. A page that mentions an issue or a pull request whose state changed. Find it with `grep -rn "issue={N}\|pr={N}" docs-site/src`.
3. A row of `docs-site/src/data/status.yml` whose area a merged pull request touches.
4. A page with an `Example` whose file was renamed or deleted, or whose anchor text changed (the build fails by itself, but check before).
5. The references that mirror the whole code: `reference/env-vars` (a new or removed `MCRS_*`), `reference/commands` (a new command), `crates/overview` (a new, removed or renamed crate, and the fact `crates`), `reference/specs` (a new file in `docs/spec/`).
6. A new frozen entry in `docs-site/src/data/news.yml` and its heading in `project/news`, by the section "News entry" below.
7. A changed `assets/minecraft/version.json`: go through `contributing/new-snapshot.mdx`, section "Docs checklist".

For each item read the diff (`git diff $BASE..origin/main -- <file>`) or the description of the pull request (`gh pr view N -R andreypfau/mcrs`). The commit title is not enough.

## News entry

1. FROM is the `to` of the newest entry in `docs-site/src/data/news.yml`. TO is the `origin/main` commit of this run, the same as `docs_commit`. If FROM equals TO, add nothing.
2. If a tag lies inside FROM..TO, write two entries: FROM..<tag commit> with `tag`, then <tag commit>..TO. Keep the data newest first; do not create an empty range when TO is the tag commit.
3. Compute counts, never remember them. Run `node docs-site/scripts/news-range.mjs FROM TO` from the repository root for each range. The script gets `commits` from `git rev-list --count FROM..TO` and `all`, `prs` and distinct `authors` from `gh pr list -R PfauLabs/mcrs --state merged --base main --search "merged:>=<date of FROM>" --limit 1000 --json number,title,author,mergeCommit`, keeping only rows whose `mergeCommit.oid` is in `git rev-list FROM..TO`. Keep every title verbatim and untranslated. Set `date` and `from_date` from `git show -s --format=%cs`; `id` is the date of TO, with a suffix if another entry has that date.
4. Read the body of each kept pull request. Lead with up to about ten important changes for players, admins and library consumers, fewer when the range is mostly internal work. Describe what the reader can now do or what behavior changed in plain words. Follow with important developer changes, also in plain words. Keep internal refactors, test-only work and minor details only in `all`, preserving its original pull request titles. Do not turn a headline into a list of types, fields or enum variants, and do not invent performance gains. While the core has no external consumers, leave `breaking: []`, keep `project/breaking` a hidden draft, and do not add links to it or maintain migration instructions. Existing breaking data stays frozen and is not displayed in news.
5. Each highlight is one sentence of at most 40 words in both `en` and `ru`. Issue and pull request numbers belong only in `prs` and `issues`; ordinary numeric values remain in the sentence. Both arrays and both languages are required. Apply the state table of step 5 to the claim, not the whole area: a tested feature delivered by a merged PR is `works` even if follow-up issues remain; narrow the claim and name those limits. Use `partial` or `wip` in `states` only when the claim itself needs that state; a specification alone is not working behavior. Keep at most 30 highlights without filling a quota. Check each name, command, default and number against the code at TO before writing it; what cannot be checked goes into the report, not into the entry.
6. `project/news` in both languages shows only the current documentation update, with a date heading and `<News id="..." />` for each range of that update. Move all earlier entries to `project/news-archive`, newest first, each inside `<details>` with its date range in `<summary>`. Keep ISO dates in English headings and use `dd.MM.yyyy` in Russian. Keep a short link to the archive on the news page; totals and compare links belong to each entry.
7. Never edit or recount an older entry. The only exception is a statement that was wrong when written: fix it, set `corrected: <today>` on the entry, and name the correction in the report. A later change is an item in a newer entry.

## Step 3. A decision for each page

The writing rules of steps 5 to 7 apply to every edit, this step included. Read them before the first edit.

For a page of the list, the answer is one of three:

- The text is still right. Then you change only `verified`.
- The text is out of date. You fix the text, EN and RU, then `verified`.
- You cannot tell. You do not touch the text, you do not move `verified`, and you write it into the report.

A change that does not alter the behavior a page describes (a refactor, a rename of a private item, tests) does not change the text. The docs grow only from what the reader sees: new behavior, a new public API, a new setting, a lifted limit, a closed issue.

On the way, collect the list of "homeless" items: new behavior or API from merged pull requests that has no place on any page, and pages that grew past 1500 words. Step 4 takes this list.

## Step 4. New pages and sections

Commit the edits of existing pages from step 3 first, then come here. If the homeless list is empty and no page grew past 1500 words, skip this step.

### 4.1. The analyst agent

You do not decide on the structure yourself. Start one agent (a subagent if your tool has them, read only) with this brief, with the data filled in:

```
You analyze the structure of the mcrs docs. Edit nothing, only read and answer.

Site: docs-site/src/content/docs/en/<group>/<slug>.mdx. The groups and their order are set in docs-site/astro.config.mjs (sidebar). The rules of the site: docs-site/src/content/docs/en/contributing/docs.mdx. A page has one kind (tutorial, how-to, reference, explanation) and a size of 1-4 screens.

Merged into main from <BASE> to <HEAD> and with no place in the docs:
<list: pull request, what it gives the reader, which files>

Pages that outgrew their size:
<list with word counts>

Read the headings and first paragraphs of all EN pages, and the whole text of the pages near the topic. Answer:
1. Is a new page needed? First check whether a section on an existing page solves it. A new page is justified if the material has its own reader question and its own kind, or if the receiving page would pass 4 screens.
2. Is a new sidebar section needed? It is justified by 3 or more pages with a shared audience that do not fit the current groups. One page does not justify a section.
3. What of the existing text must move there. A section or a page made only of new material is almost always a mistake: find the paragraphs and sections on existing pages that belong to the same topic and propose to move them. For each, name the file and the heading of the section.
4. What stays at the old place after the move: a link, one sentence, nothing.

Answer format, one block per proposal:
- Type: new page | new section | split a page | create nothing
- Path: en/<group>/<slug>.mdx, kind, place in the sidebar (after which page)
- The reader question it answers, in one sentence
- Why the existing pages are not enough
- Content: a list of sections. Each is marked "new: PR #N" or "moves from <file>#<heading>"
- What changes on the donor pages
- Which URLs stop existing
- Risk: what can go wrong
If nothing must be created, say so and explain where to add the material.
```

Check the answer yourself on two points before you bring it to the user: the files and headings it names exist, and the proposed path is free.

### 4.2. The consent of the user

Ask for consent for each proposal through your question tool, up to 4 proposals in one call. Before the question, write for each proposal:

- what is created: path, title, kind, place in the sidebar;
- why: the reader question and why the current pages are not enough;
- what goes in: a table "section, from where (new from PR #N, or moved from a page)";
- what changes on the old pages and which URLs disappear;
- what happens if the user says no: where the new material goes then.

Answer options: create as proposed, create without moving the old text, do not create and add to an existing page, postpone. Create nothing without the answer "create". Write a refusal or a postponement into the report with the proposal.

### 4.3. Creation

- A page is created in EN and RU at the same path. The frontmatter of the EN file follows the schema in `docs-site/src/content.config.ts`: `kind`, `audience`, `stability`, `tracking`, `sources`, `verified`, `sidebar.order`. The RU file carries only `title`, `description`, `sidebar` and `translated_from`.
- A move of text is a move, not a copy. The donor page keeps what the user approved (a link or one sentence). One fact lives in one place.
- Check every statement of the moved text against the code at `origin/main` and update it, since it moves anyway. Then add the new material.
- If a URL disappears (a page is renamed, deleted or split), add an entry to `redirects` in `docs-site/astro.config.mjs` and fix every link to the old address: `grep -rn "<old path>" docs-site/src`.
- A new sidebar section: a folder in `en/` and `ru/`, an entry in `sidebar` in `astro.config.mjs` with `translations.ru`, and the group name in the lists of groups in `contributing/docs.mdx` (en, ru) and `docs-site/README.md`.
- Link the new page from the pages near its topic (sections "What next") and from `index.mdx` if it is a new section. A page with no incoming links is not done.
- One commit per approved proposal: `docs(site): add a page about <...> and move <...> into it`.

## Step 5. How to write. One way for each thing

Write each thing the way the sections "Components" and "Style" of `docs-site/src/content/docs/en/contributing/docs.mdx` say. Write a state of an area as a row in `docs-site/src/data/status.yml` by the `status` schema of `docs-site/src/content.config.ts`. Run only commands for the reader that you ran in this run.

The status page starts with short `summary` text from selected status rows, naming only implemented features. Keep each summary consistent with its row's evidence and `works` text; it does not claim that the whole area is complete. The detailed table and its limits stay in a closed disclosure, with works before partial and WIP.

### Status for an issue

The state lives in `issues.yml`. In the text you write `<Status issue={N} />`, and the component takes the badge from the registry. A new issue first gets a line in the registry. A change of state is one line in the registry.

Outside `News`, there is no form without a badge, the lists "what to follow" included. `News` alone uses compact links: the number for `works`, and the number followed by its badge for another state. Do not write a number as plain text (`#N`, "PR #N", "issue #N"), and do not put "PR" before a pull request badge. Do not write the state in words next to the badge ("is open", "(closed)", "a closed decision"): the badge shows it.

The badge stands next to the statement it belongs to. In one paragraph an issue gets its badge once, at the first mention.

### How to find the state

Run `gh issue view N -R andreypfau/mcrs --json state,stateReason,labels,title,closedByPullRequestsReferences` and apply the table. Memory and the text of the old page are not sources.

| State | Condition |
|---|---|
| `works` | the issue is closed as completed, and a test shows it. Name it in `sources` |
| `partial` | part is merged (a merged pull request or code exists), and the issue is open or the rest moved to another issue |
| `wip` | the issue is open, and there is no code for it or the code is not merged |
| `undecided` | the label `needs-decision`, or there is no issue at all |
| `declined` | an issue with the label `decision` closed with a refusal, or closed as not planned |

A closed issue without a test gets `partial`, not `works`, and goes into the report.

## Step 6. Frontmatter and translation

- `verified` of an EN page after the check: `snapshot` from `version.json`, `commit` is the short hash of `origin/main` you checked against, `date` is today. Move it only on pages you really checked against the code. Do not move it in bulk.
- `docs_commit` and `docs_commit_date` in `docs-site/src/data/facts.yml` (the banner on the home page): the short hash of `origin/main` that the whole run checked against, and its date from `git show -s --format=%cs <hash>`. Move them in every run, even if no page changed. `npm test` fails if the date does not match the commit.
- `sources`: add the files the new text relies on. Replace a renamed file with its new path. Take paths from `git ls-files`, not from the text of an issue.
- `stability` and `tracking`: when the tracked issue is closed and the text no longer changes, the page becomes `stable` and `tracking` becomes empty. A page that is not `stable` always has `tracking`.
- Preserve `show_metadata: false` on the introduction and status summary. Their metadata remains available to checks but is hidden from readers. On other pages, sources, verification and related issues share one collapsed footer block.
- The RU page is edited in the same commit as the EN page: the same structure, the same order, no content that EN does not have. `translated_from` gets the same hash as `verified.commit`.
- A RU file carries `title`, `description`, `sidebar` and `translated_from`, plus `draft: true` when its English pair is a draft. The metadata is inherited from EN.
- Display Russian dates as `dd.MM.yyyy`, including news ranges and verification dates. Keep ISO dates in frontmatter, YAML data and identifiers.

## Step 7. Content and style

Follow the section "Style" of `docs-site/src/content/docs/en/contributing/docs.mdx`, and its section "Clean-room in docs".

## Step 8. Checks before a commit

All commands run from `docs-site/`. Any failure is fixed, not worked around.

```bash
npm test
npm run check
npm run build
grep -rnE '[—–…“”‘’«»]|ё|Ё' src/content/docs src/data src/content/i18n                                                        # empty
grep -rnE '(^|[^[{=/&a-zA-Z0-9`#])#[0-9]{2,4}\b' src/content/docs                                                        # empty: an issue or PR number only through Status
diff <(cd src/content/docs/en && find . -name '*.mdx' | sort) <(cd src/content/docs/ru && find . -name '*.mdx' | sort)     # empty
```

`npm test` already fails on `state=` next to `issue=`, on bare issue and pull request links, on a typed snapshot id and on a missing `sources` path. For each changed EN and RU pair, compare the number of headings, `<Example`, `<Status`, `<Aside` and table rows: it is the same.

## Step 9. Remove signs of AI writing from the changed text

This pass covers only the text this run added or changed, never the whole site. A bare diff is not enough: a sign of AI writing often spans a whole paragraph, a list or a section, and a changed half-sentence can make its neighbor sound wrong. So the diff carries the whole section around each change. The markdown diff driver of git treats headings as function lines, and `-W` prints the whole function:

```bash
ATTR=$(mktemp) && echo '*.mdx diff=markdown' > "$ATTR"
DIFF=$(mktemp -t docs-run).diff
git -c core.attributesFile="$ATTR" diff -W $RUN_START -- docs-site/src/content/docs > "$DIFF"     # MDX: the whole section around each change
git diff -U8 $RUN_START -- docs-site/src/data/status.yml docs-site/src/data/news.yml docs-site/src/content/i18n >> "$DIFF"    # data: the whole row around each change; news: only the new entry is in scope
```

The diff covers commits and the working tree together. In it:

- A block is a run of lines between two blank lines: a paragraph (one line, since the site has no hard wrap), a whole list, a whole table, the body of an `Aside`. In `status.yml` it is one row, from `- id:` to the next one.
- In `news.yml`, only the new entry is in scope; leave older entries frozen unless this run reports a correction of a statement that was wrong when written.
- In scope: every block with an added line (`+`), and every block right before or after a removed line (`-`), because a removal can break the flow of its neighbors. The whole block is in scope, not only the changed line.
- Context only: the rest of the section. Read it to judge tone and repetition, but do not edit it.

Give the pass to one agent with no context of this run (a subagent if your tool has them; otherwise do it yourself after you re-read only the guide and the diff). The brief:

```
You remove signs of AI writing from the text that one docs update of mcrs changed. Work in <worktree>, branch <branch>.

Read first:
- <GUIDE>: the current wikitext of Wikipedia:Signs_of_AI_writing. Use the sections under "Content", "Language and grammar", "Style" and "Communication intended for the user". Skip the parts about Wikipedia markup, citations and article creation.
- <DIFF>: the change of this run, with the whole section around each change. In scope: every block (a paragraph, a whole list, a whole table, the body of an Aside, a row of status.yml; a block is a run of lines between blank lines) that has an added line (+), and every block right before or after a removed line (-). Edit the whole block, not only the changed line. The rest of each section is context: read it to judge tone and repetition across paragraphs, do not edit it.
- docs-site/src/content/docs/en/contributing/docs.mdx: the rules of the site. They win over the guide on a conflict.

For each block in scope, find the signs the guide lists (inflated significance, AI vocabulary, negative parallelisms, rule of three, vague attributions, superficial -ing analyses, filler, promotional tone, sycophantic or chatty phrases, and so on) and rewrite the block in plain words. A sign that only shows across paragraphs (the same claim or the same sentence shape repeated) counts if one of the paragraphs is in scope; fix it there. Keep:
- every fact, number, link, component (<Status>, <Example>, <Aside>, {fact(...)}) and frontmatter field as it is;
- the EN and RU versions in step: a change in one language gets the matching change in the other;
- the line count of tables and lists.
Do not touch blocks outside the scope. Do not rewrite text that has no sign of AI writing.

Then run from docs-site/: npm test && npm run build. Commit once: docs(site): remove signs of AI writing from the text of this docs update. Report each changed block as "file, heading: before -> after, sign from the guide", at most 40 lines.
```

Review the report. Revert any change that altered a fact or broke the EN and RU match, and run step 8 again.

## Step 10. Commits

One commit per logical cause (one pull request or one topic), not one per file and not one for everything. The message is in English in the style of the repository, and the body names the pull request or issue that caused it:

```
docs(site): describe the join event that #701 added
```

## Step 11. Report

End the answer with a report in this form:

- Base and head: `<BASE>..<HEAD>`, the number of commits, the number of pull requests looked at.
- A table "page, what changed, cause (pull request or issue)".
- News: each new range and its measured counts, highlights, breaking items and `all` rows; any older entry corrected with `corrected`, and why its statement was wrong when written.
- Issues whose state changed: number, before, after, by which sign.
- Pages checked without text edits (only `verified` moved).
- New pages and sections: what the analyst proposed, what the user approved, refused or postponed, what was created and what moved where.
- The AI writing pass: the size of the fetched guide, the number of blocks in scope and of blocks changed, and the changes you reverted.
- What is not done and needs a decision of the user: closed issues without a test, places where you could not tell whether the text is right, disagreements of the contract with the code of the components.
- The last lines of `npm run build` and the result of the checks of step 8.

Ask the user your questions in one batch at the end, not on the way. On the way ask only when you cannot go on without an answer (a dirty tree, a merge conflict, more than 15 pages) and for the consent to create a page or a section in step 4.
