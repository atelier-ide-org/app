---
name: Git
category: vcs
icon: icons/git.svg
summary: Commit, branches, history, diff, push/pull, stash, conflicts and annotations, with the
  installed git.
tags: [blame, merge, rebase, branch, commit, vcs]
---

# Git

The built-in Git plugin uses the installed `git` command (2.26 or newer).

## Commit window

**Alt+0**, on the left rail: changes, conflicts and unversioned files, with checkboxes. Only the checked files are committed, without going through the index.

- **Amend** the last commit and **Sign-off** options, **Commit** and **Commit and Push…**.
- Context menu: diff, open, history, rollback, add to Git or to `.gitignore`, copy the path.
- **Stash** tab: stash, apply, pop, drop, and see the files of a stash.
- **Changelists**: the changes are grouped in named lists; a new change goes to the active list, and only its files are checked at first. Move a file by drag and drop or with **Move to Another Changelist…** (**F6**); create, rename, delete or set active a list from its context menu. The lists are kept in `.atelier/changelists.json`.
- **Shelve Changes…** puts changes aside as a patch in `.atelier/shelf` and takes them out of the working copy; the **Shelf** tab lists them, **Unshelve** applies them back with a three-way merge that reports the conflicts.
- **Partial commit**: the hunks of the file selected have checkboxes under the list, and so has each change in the diff of the file; both stay in step.

## Git window

**Alt+9**, on the bottom rail: the log with the branch graph, branch and tag badges, filters by text, hash, author or branch, and the history of a file. The details of a commit show its message and its files.

Actions: checkout, new branch, tag, cherry-pick, revert, reset (soft, mixed, hard, keep) and undo the last commit. The **Console** tab lists the git commands the IDE ran and their output.

- **Interactively Rebase from Here…** (menu of a commit) lists the commits from that one to HEAD, oldest first: each is picked, reworded (its new message written in the dialog), squashed (with a message of its own, or the messages one after the other), fixed up or dropped, and moved by its handle or with **Alt+Up** / **Alt+Down**. The rebase runs without an editor, local changes stashed and restored; a conflict stops it, and the Commit window then offers **Continue**, **Skip** and **Abort**, with its progress.
- **Cherry-Pick Selected Changes…** (menu of a file of a commit) lists the changes of that file in the commit, each with a checkbox, and applies the ones checked to the working tree.

## Branch widget

In the title bar: the current branch, the commits ahead and behind, the operation in progress. It gives access to:

- local and remote branches, smart checkout (stash, checkout, then restore), create, rename and delete branches, merge and rebase;
- update (pull with merge or rebase, with autostash), push (outgoing commits, force-with-lease, tags), fetch;
- checkout of a tag or a revision, and the remotes.

## Diff and conflicts

- **Diff** side by side or unified, with navigation between differences (**F7** / **Shift+F7**) and hiding of unchanged lines.
- **Conflicts**: accept yours or theirs, mark as resolved, or merge chunk by chunk in the resolution window. A merge, rebase or cherry-pick in progress can be aborted or continued.

## In the editor and the tree

Markers for the lines added, changed or deleted since HEAD, one continuous bar over neighbouring lines; the mouse on the marker of a change or of a deletion shows what the lines were. **Git Blame** annotations come from a right click on the line numbers. The project tree is colored by Git status, and the submodules (`.gitmodules`) have an icon and a color of their own, with their address under the mouse.

## More

- Create a repository or clone one, from the widget or Search Everywhere.
- Operations run in the background, and the status refreshes every 5 seconds or when you come back to the window.
- Open files are saved before a commit, a checkout or an update, then reloaded if they changed on disk.
- The plugin is automatic (`"git": "auto"` in `.atelier/config.json`): on while the project has a `.git` (a folder, or the file of a worktree or a submodule), so it comes on by itself after a `git init`, and off without one. Turning it on or off in the Plugins window decides for the project.

| Shortcut | Action |
| --- | --- |
| Ctrl+K | Commit |
| Ctrl+Shift+K | Push |
| Ctrl+T | Update project (pull) |
| Alt+0 / Alt+9 | Commit / Git windows |
| F7 / Shift+F7 | Next / previous difference |
| Alt+Up / Alt+Down | Move a commit in the Interactive Rebase dialog |

## GitHub

**GitHub** is a sub-plugin of Git: it runs only while Git is on, and can be turned off by itself in the **Plugins** window. It shows in projects whose repository has a GitHub remote, or a `.github` folder.

- The **Pull Requests** window, on the right rail, lists the pull requests of the repository: all of them, mine or the ones waiting for my review, open, merged or closed, with their author, their branches, their checks and their review; a search filters them.
- A pull request opens with its description (Markdown), its files (each opens its diff in a tab, or shows its lines to comment on them), its reviews, the comments of its reviews by conversation and its conversation. A conversation opens its file at its line; one whose code changed since is marked *outdated*.
- From there: **Check Out** its branch, write a comment, submit a review (**Approve**, **Request Changes** or **Comment**) with the comments written on lines, **Merge…** (merge commit, squash or rebase, after a confirmation, the branch deleted if asked) or **Close**. **Create Pull Request…** pushes the current branch and opens one into the base chosen, as a draft if asked.
- It goes through the GitHub CLI: install [`gh`](https://cli.github.com) and sign in with `gh auth login`.
- On **GitLab** (a remote on gitlab.com or on a server whose name has `gitlab`), the same window lists, opens, checks out, comments, approves, merges and closes the merge requests, and creates them, with the GitLab CLI: install [`glab`](https://gitlab.com/gitlab-org/cli) and sign in with `glab auth login`. Without it, the window says so.
- It brings the [schemas](../languages/json#schemas) of the workflows of GitHub Actions (`.github/workflows/*.yml`) and of `.github/dependabot.yml`: their values are checked, their keys completed and described under the mouse.
- Search Everywhere: **GitHub: Show Pull Request** (the one of the current branch), **GitHub: Pull Requests**, **Create Pull Request…**.
