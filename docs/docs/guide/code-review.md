# Code review

The review window, Review Pal, is where you read pull requests, have an agent review them and submit your review to GitHub.

![The review window](../screenshots/review-window.png)

## Open a pull request

- From the palette: <kbd>↵</kbd> to view a pull request, <kbd>⌘</kbd> <kbd>↵</kbd> to review it.
- From the review window: paste a URL (`https://github.com/owner/repo/pull/123`) or `owner/repo#123` in **Paste PR URL**. <kbd>↵</kbd> starts a review, the arrow button lets you **View**, **Review** or **Review with template**.
- From the menu bar: **Reviews**.
- From a review request notification.

Every pull request you open stays in the **Reviews** list on the left, with its status.

Toggle a filter next to **Reviews** to show only part of the list, or toggle it off to show everything:

- **To review**: still needs your review and nothing blocks it.
- **Not ready**: a draft, failing checks or merge conflicts.

Pull requests approved on GitHub, merged, closed, or that you reviewed with no new commits since are in neither. Statuses refresh every 5 minutes.

## AI reviews

Git Pal clones the repository, checks out the pull request in its own worktree and asks your agent to review it. The agent gets the description and the existing discussion, so it doesn't repeat what's already been said.

Pick the agent, called the harness, and its model in [Settings > General](./settings#general). Agents only read files and run git, they can't change your code or talk to GitHub.

While it runs, the button reads **Reviewing with Claude Code**. Click **Cancel** to stop it. Hover the harness logo next to the status to see who reviewed, with which model and template, and when.

### Templates

A template holds the instructions the agent follows. Without one, the built-in instructions focus on bugs, security, performance and maintainability.

![The template picker next to Review](../screenshots/review-template-picker.png)

Click **Manage templates…** at the bottom of the reviews list to create one:

| Field | Purpose |
| --- | --- |
| Name | Shown in the template picker |
| Instructions | What to look for. The output format and the discussion are added for you |
| Risk guidelines | Rules for the [risk](#risk) of merging, e.g. "migrations are always high" |
| Skills | Installed agent skills the review must use |
| When to use | A regex on `owner/repo`, e.g. `^acme/` |
| Default template | Used when no matcher accepts the repository |
| Auto-review | Reviews pull requests requesting you, or your team, as code owner |
| Skip approved | Doesn't auto-review pull requests whose required reviews are already met, on by default |
| Claim for team | Assigns you when auto-reviewing, so teammates in the requested code owner team skip it. The author is ignored, and you're unassigned if the review fails or is cancelled. Off by default |
| Skip labels | Labels keeping a pull request from being auto-reviewed, `do not merge` and `do not review` by default. Case, spaces, dashes and underscores are ignored |
| Auto-approve | Approves [clean reviews](#auto-approve) without asking |
| Max risk | Highest risk auto-approved: minimal (default), low or medium |
| Require green CI | Auto-approves only once CI checks pass |
| Comment | Posted with auto approvals. `{risk}` is the risk level, `{reasons}` its reasons as a list, `{note}` mentions an overridden [policy](#repository-policy). Empty posts `Approved automatically by Git Pal{note}, {risk} risk:` then the reasons |
| Override repository preferences | Ignores the repository's [policy](#repository-policy), approvals mention it. Off by default |

Drag templates to reorder them. **Auto** picks the template used last time on that pull request, else the first one whose matcher accepts the repository, else the default one, else the built-in instructions.

### Risk

The agent rates the risk of merging the whole pull request, shown as a gauge next to the status. Hover it for the **Merge Risk Assessment**: the reasons, how sure the agent is, a rating per factor (blast radius, sensitive areas, test gaps, rollback difficulty) and the files driving the risk. Click a file to open it.

![The merge risk assessment](../screenshots/review-merge-risk.png)

| Risk | Meaning |
| --- | --- |
| Minimal | No runtime behavior change, e.g. documentation, comments or tests only |
| Low | Small and isolated change, easy to revert |
| Medium | Changes existing behavior or shared code |
| High | Migrations, security, public APIs, infrastructure or large refactors |

Each factor uses the same levels, high always being the risky end:

| Factor | High means |
| --- | --- |
| Blast radius | The change can affect much of the product and its users |
| Sensitive areas | It touches security, authentication, payments, data or infrastructure |
| Test gaps | Tests barely cover the change |
| Rollback difficulty | Hard to undo, e.g. migrations or published APIs |

Factors explain the level, auto-approve only looks at the level.

A template's **Risk guidelines** adjust both, they take precedence over the levels above. For example:

```md
- Files under `migrations/` are always high risk, rollback difficulty is high.
- `billing/` is a sensitive area.
- Changes to `src/legacy/` have test gaps, it has no tests.
- Copy changes in `locales/` are minimal risk.
```

A pull request adding a migration is then rated high with a high rollback difficulty, even if it's small. A translation fix stays minimal, so it can be auto-approved.

### Auto-approve

With **Auto-approve** on, a review is approved when it ends if:

- the risk is at most the template's **Max risk**, and the agent isn't unsure about it,
- there are no error or warning comments, nor notes waiting to be submitted,
- no commits were pushed during the review,
- CI checks passed, unless **Require green CI** is off.

Otherwise, hover the risk to see why it wasn't approved. With **Auto-review** on and [review request notifications](./settings#notifications) enabled, code owner review requests are reviewed as they arrive, so they can be approved without you. Drafts, approved pull requests and those with a skip label wait until marked ready, no longer approved or unlabeled.

### Repository policy

Share auto review and approval rules with everyone reviewing a repository by committing `.github/git-pal.yml`, or `.git-pal.yml` at the root. It's read from the pull request's base branch, so a pull request can't loosen the rules it's reviewed with.

```yaml
# yaml-language-server: $schema=https://fkhadra.github.io/git-pal/git-pal.schema.json
version: 1
auto_review:
  skip_labels: [do not merge]
  skip_approved: true
  claim_for_team: true
auto_approve:
  max_risk: low
  require_green_ci: true
  skip_paths: [".github/workflows/**", "**/migrations/**"]
```

The [schema](https://fkhadra.github.io/git-pal/git-pal.schema.json) brings completion and validation to editors supporting it.

With a matching template, the stricter of the two applies:

| Field | Applied |
| --- | --- |
| `enabled` | `false` turns auto review or approval off, `true` never turns on what the template leaves off |
| `skip_labels` | Both lists |
| `skip_approved`, `claim_for_team`, `require_green_ci` | On when either is |
| `max_risk` | The lower one |
| `skip_paths` | A pull request changing a matching file isn't auto-approved |

Turn on **Override repository preferences** in a template to ignore the policy, auto approvals then say so. Without a matching template, the policy applies on its own only with [Follow repository policies](./settings#reviews) on, using the built-in instructions. Unset fields then take a new template's defaults, and `enabled: true` is needed to auto review or approve.

The review shows **Repository policy** or **Overriding repository policy** next to the status. An invalid file is ignored, with a warning on the review.

The policy is shared defaults, not enforcement: anyone can override it. Rely on branch protection and code owners to enforce reviews.

### New commits

When the pull request changes after a review, a banner offers to **Review new commits**, keeping existing comments, or to **Re-review everything**. To start over at any time, use **Review again** in the **⋯** menu. AI comments you haven't posted are replaced, your notes are kept.

## Comments

AI comments are tagged **Error**, **Warning** or **Info**, and appear under the lines they're about. Nothing is posted until you say so:

- **Add to review** queues the comment. It then reads **In review**, hover it to **Remove** it.
- The pencil edits it.
- **Ask AI** sends it to the [agent chat](#agent-chat).

### Your notes

Click a line number to comment on it, drag or <kbd>⇧</kbd>-click to comment on several lines, or use the file header's button to comment on the whole file. Type `@` to mention someone and `:` for emoji. <kbd>⌘</kbd> <kbd>↵</kbd> saves the note.

Notes and queued AI comments are posted with your next review.

### GitHub threads

Existing review threads show in the diff. Open them on GitHub, ask the agent about them, or edit and delete your own.

## Submit

![The submit review popover](../screenshots/review-submit.png)

**Submit review** shows how many comments are pending. Write an optional summary and pick:

- **Comment**: feedback without explicit approval.
- **Approve**: approve the changes.
- **Request changes**: feedback that must be addressed before merging.

## Status

| Status | Meaning |
| --- | --- |
| Todo | Not reviewed yet |
| In progress | An agent is reviewing, or there's something to submit |
| Approved | You approved, or, on the open pull request, its required reviews are met on GitHub |
| Change requested | You, or a reviewer on GitHub for the open pull request, requested changes |
| Feedback submitted | You commented |
| Merged, Closed | Merged or closed on GitHub before you submitted a review |

Your reviews count whether submitted from Git Pal or on GitHub. A new commit or a pending comment puts a submitted pull request back in progress.

## Files and diff

- The file tree shows each file's changes and comments, colored by severity. Switch between tree and list, search with <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>F</kbd>, filter by status (Modified, Deleted, New file, Renamed), and show **Only files owned by me** when the repository has a `CODEOWNERS` file.
- Tick **Viewed** to dim a file and jump to the next one. A viewed file that changes is unticked.
- Switch between split and unified diffs with <kbd>⌘</kbd> <kbd>S</kbd>. Narrow windows switch to unified on their own.
- Expand hidden lines around each hunk, and find in the file with <kbd>⌘</kbd> <kbd>F</kbd>.

## Conversation and summary

The header buttons open the pull request's **Conversation** (description, reviews and comments) and the agent's **Review summary**. A dot marks a summary you haven't read.

## Open in your editor

The **⋯** menu opens the pull request's worktree in your editor, or copies its path. Git Pal finds VS Code, Cursor, Windsurf, Zed, Sublime Text and the JetBrains IDEs.

## Agent chat

![The agent chat next to the diff](../screenshots/review-agent-chat.png)

Press <kbd>⌘</kbd> <kbd>I</kbd> to chat with the agent about the pull request. It runs in the pull request's worktree and sees the file you're on. Type `@` to add files or comments as context. Chats are saved per pull request, find older ones in **History**.

## Shortcuts

Windows and Linux use <kbd>Ctrl</kbd> where macOS uses <kbd>⌘</kbd>. Hold <kbd>⌘</kbd> to see shortcut hints on buttons, press <kbd>⌘</kbd> <kbd>/</kbd> to list them.

![Shortcut hints shown while holding ⌘](../screenshots/review-shortcut-hints.png)

| Action | macOS |
| --- | --- |
| Hide or show reviews | <kbd>⌘</kbd> <kbd>B</kbd> |
| Previous file | <kbd>⌘</kbd> <kbd>[</kbd> |
| Next file | <kbd>⌘</kbd> <kbd>]</kbd> |
| Check for updates | <kbd>⌘</kbd> <kbd>R</kbd> |
| Split or unified view | <kbd>⌘</kbd> <kbd>S</kbd> |
| Submit review | <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>↵</kbd> |
| Open on GitHub | <kbd>⌘</kbd> <kbd>O</kbd> |
| Agent | <kbd>⌘</kbd> <kbd>I</kbd> |
| Keyboard shortcuts | <kbd>⌘</kbd> <kbd>/</kbd> |
| Find in file | <kbd>⌘</kbd> <kbd>F</kbd> |
| Search files | <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>F</kbd> |
| Paste pull request URL | <kbd>⌘</kbd> <kbd>N</kbd> |
