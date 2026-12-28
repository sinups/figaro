---
name: git-flow
description: Use before creating a branch, committing, pushing, opening or merging a pull request in this repository. Covers branch names, commit messages without AI co-authors or "Generated with" lines, PR text, and who may merge. Use also when asked to "commit", "make a branch", "open a PR", "merge" or "push", in any language.
---
# Branches, commits and pull requests

## Hard rules
1. Nothing goes to `main` directly: every change is a branch and a pull request.
2. No AI credit: no `Co-Authored-By`, "Generated with…", session links or tool names in commits, pull requests and comments. The hook `scripts/hooks/commit-msg` refuses such a commit; do not turn it off or use `--no-verify`.
3. No force-push to a shared branch. To correct history, make a new commit.
4. A maintainer approves the merge. Push and merge only when the person you work for has said so.
5. Merge only after the checks of the last commit have passed, never "on the way".

## Steps
1. Once per clone: `git config core.hooksPath scripts/hooks`.
2. Start from a fresh `main`: `git switch main && git pull --ff-only`.
3. Branch `<type>/<short-with-hyphens>`: `feat` something new, `fix` a correction, `docs` documents, `refactor` the same behaviour reworked. Example: `feat/forbidden-apps-in-engine`.
4. Small commits, one idea each. The message: a first line of up to 72 characters in the imperative ("Add …", "Fix …"), an empty line, then why.
5. Before pushing, run the `review` skill. If a check fails, do not open the pull request.
6. Push: `git push -u origin <branch>`.
7. Open: `gh pr create --base main --title "<the commit's first line>" --body-file <file>`. The body has "What", "Why" and "How it was checked" (the commands that ran and what they showed). Say what was not checked, Windows in particular. No signatures or emoji stamps.
8. If `main` moved on: `git merge origin/main`, or rebase and `git push --force-with-lease` to your own branch only, when allowed.
9. Merge when approved and green: `gh pr merge <N> --squash --delete-branch`. The squash commit takes the pull request's title.

## From main to people
`main` is not a release: people get a version only after a pull request with the version, a maintainer's yes, a pre-release tried on both systems and a second yes ("Releases" in `app/README.md`). An agent prepares and tests these steps; it does not approve them, start a release or put files on the site unless the maintainer it works for has said so for that version.

## Pitfalls seen here
- `gh` in a detached worktree does not know the repository: pass `--repo <owner>/<name>`.
- The release workflow needs `-f version=` equal to the version in `app/Cargo.toml`, even for a check run.
- After a squash merge, a branch built on top of the merged one is rebased with `git rebase --onto origin/main <old-base> <branch>`.

## When you're done
Give the link to the pull request and say what is still unchecked.
