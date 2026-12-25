# The Files Page: Implementation Plan (issue #91)

> **For agentic workers:** implement task by task. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** The Files view answers two questions: does Claude keep reading the same file, and what did it change? The same rows in `cctop run`, the pane and `cctop query files-page`.

**Architecture:** `src/files_page.rs` builds the page with every word finished. `src/ui/files_page.rs` holds the geometry and draws it in the TUI; `plugin/hooks/views/files-page.tsx` is its twin, row for row. Text cells only, so no chart spec, no `pane_draw`, no wasm. Today's table stays whole and becomes what a press on a count line opens.

**Spec:** issue #91, rules in #66. Approved drawing: `.claude/design-approved/files-1.png` (without the letter `p`, decided 2026-12-23). Pattern to copy: #88's `src/coach_page.rs`, `src/ui/coach_page.rs`, `plugin/hooks/views/coach-page.tsx`, `tests/pane/coach-page.test.ts`.

## What the code says today (read on 1c77407)

1. **`cctop query` never has line counts.** The ticket assumes it does. `files::numstat` runs only in `src/attach.rs:67`, for `cctop run`. `load.rs` never calls it, so `query files`, `serve` and the pane always answer "not a git repo or no diff". Without Task 1 the pane's second section could never show lines.
2. **The TUI's counts are wrong in four cases:** the base is `HEAD` when cctop attached, not when the session started, so earlier commits of the session vanish; a session in a subfolder of a repository matches nothing (git prints paths from the root); a new file git does not track has no count; a renamed file prints as `{a => b}`.
3. **`query files` is an array.** Installed plugins read it (`tests/query_compat.pins`, `.shapes`), so a page cannot go inside it. It needs a verb of its own.
4. **`unsupportedVerbs`** prints a line under the pane for each verb an older `cctop` lacks. The new verb must not.

Checked by hand in a throwaway repository: `git rev-parse --verify 'HEAD@{<ISO time>}'` gives the commit the checkout was on at that time and exits 0 with the oldest entry when the log is shorter; `ls-files` fails as a whole when one path is outside the repository; git's messages are localized, so only exit codes and `-z` output may be read. A `--numstat` of this whole branch took 0.38 s of CPU, `ls-files` for one path 0.02 s: ask for the session's files only.

## Global constraints

- Only this worktree, branch `fluid-0.12.0`, local commits with `(#91)` in the subject and the session's two attribution lines. Never `git stash`, never `git add -A`. Do not commit `HANDOVER.md`, `.claude/` or this plan. No local paths, session ids or email in what is committed.
- No push, no GitHub writes, no login or model call; the harness is the only way to run Claude Code, at most two panes, temporary folders removed. Long runs under `caffeinate -s -i`, one after the other. The team test (#45) and the 100 ms chart test are flaky under load: rerun alone first.
- Every commit passes `make check && npm test`. Generated files are regenerated. `npm run typecheck` passes against 2.1.332. Never a local named `h`.
- cctop counts the lines of a file and drops its text. It writes nothing in the repository, its index included.
- Live checks are added as `Result: pending`.

## Decisions this plan makes (Proposed; the maintainer may object)

1. **New verb `files-page`.** `files` keeps its shape. A `cctop` without the verb gets today's table in the pane.
2. **A file stands out by rule A04's own condition**, so page and coach never disagree: read whole 3 times with no change in between (`reread_warning`), or `edit_reread_edit >= 2`. A04's own choice picks one of several (churn first, then most reads since the last change), with the path as the last tie-break. The headline's number is the table's: all reads.
3. **The prompt is A04's**, from one constant. The page puts the shown path in it, the coach the file name.
4. **Sizes are estimates** and are marked as everywhere else: `about 22k tokens`, `≈22k in one read`. The sketch has no mark. A read is worth the note from 5,000 tokens; unknown or cleared: no note.
5. **Read rows:** 3 reads or more, at most 5. **Changed rows:** at most 5. What is left is one counted line under each section.
6. **A counted line is the press** to every file, whole row, ending in `›`, like #88's Tests row. `0: files` comes back. In `cctop run` the key is `e`, `Esc` comes back.
7. **"Changed" means Claude edited or wrote it**, not that git shows a difference by someone else.
8. **The base is the commit at the session's first line** (from the reflog), for the TUI too. The TUI's `+a −d` can grow after a commit made in the session. That is a correction; it goes into the commit body for the release notes.
9. **The untested line is plain text.** The press that runs the tests stays on the Coach page. No untested edits: no line.
10. **Bars:** `▆`, the marked file `warn`, others `dim`, the rest of the bar `track`, as approved. With `NO_COLOR` the rest is blank, so a full and a short bar still differ.
11. **From 100 columns** the file that stands out and the untested line are left of the tables. With nothing standing out it is the stacked page, at most 97 cells wide.

## The words

| Where | Text |
|---|---|
| Headline | `{name} was read 6 times` |
| Reason, big read known | `One read alone took about 22k tokens, in turn 9.` |
| Reason, else | `It had not changed the last 3 times.` |
| Reason, churn, no big read | `Claude read it again between its own edits, 3 times.` |
| Next | `Next: ask Claude to read only the lines it needs.` |
| Next, churn | `Next: ask Claude to trust the result of its own edits.` |
| Button | `Put the prompt in the box`, short `Put in the box` |
| Read header | `Read most often`, `Reads` |
| Read note | `≈22k in one read`, else `never changed`, else empty |
| Read rest | `8 more files, read once or twice`; all once: `, read once`; else `, read up to 4 times`; no rows above: without `more` |
| Changed header | `Changed most`, `Lines`, `Added, removed`; without counts `Changed most`, `Edits` |
| Changed note | `+142  −38`, `+120`, `−4`; no difference left: `back as it was`; no count for this file: number `—`, `not in git` |
| Changed rest | `4 more files changed` |
| Neither read nor edited by Claude | `1 more file, touched by a command` |
| Why no lines | `No line counts: this folder is not a git repository.` / `… the session's folder is gone.` / `… git does not track these files.` / `… git did not answer.` |
| Untested | `1 edit is not tested yet`, `3 edits are not tested yet` (`State::edits_since_check`) |
| Empty | `Claude has not opened a file yet.` |

`never changed` needs: no edit, no write, no IDE edit, not `stale`, no line count above 0. Singular forms: `1 more file, read once`.

## Geometry (one definition, two twins)

`inner = columns - 2`, a margin of one cell. Table of `t` cells: marker `◆ ` 2 · name `n` · number `v`, right-aligned · 2 · bar `b` · 2 · note 16.

| Form | `t` | `v` | `b` | `n` at most |
|---|---|---|---|---|
| `Narrow`, under 60 | `inner` | 6 | none, and no gap for it | `t - 26`; under 44 cells no note either: `t - 8` |
| `Stacked`, 60 to 99, and wider without a tip | `min(97, inner)` | 7 | `min(20, 11 + (t - 60) / 4)` | `t - 29 - b` |
| `Beside`, from 100 with a tip | `min(97, inner - words - 3)` | 7 | as above | as above |

`words = min(48, 34 + (inner - 98) / 4)` in `Beside`, else `t - 2`. `n = clamp(longest full name of both sections, min(18, most), most)`, the same in both tables. Checks: 50 → n ≤ 22; 62 → t 60, b 11, n ≤ 20; 100 → words 34, t 61; 190 → words 48, t 97.

Bar: `max(1, round(value / largest * b))` cells filled, 0 for a value of 0.

**Rows, `Stacked`, as the pane shows them:** blank · headline, reason, next (3, wrapped in `words`) · blank · button · blank or `✓ In your prompt box, not sent.` · blank · read section ≤ 7 · 2 blank · changed section ≤ 8 · 2 blank · untested. With the view bar at most 30 rows. `Narrow`: one blank row where there are two, none at the top. The TUI has the same rows without the button and the row after it.

**Names.** Rust sends each row's `names`, longest first; a surface takes the first that fits, else cuts the last one in its middle (the end of the file name stays).

1. The path from the session's folder, else with `~`, else absolute.
2. `…/` with fewer and fewer folders, down to `…/state.rs`. A form is left out when another file of the session ends the same way.
3. For a file with such a namesake, last: `…/api/…/mod.rs`, the folder nearest the file that no namesake has at that place. Left out when no single folder tells them apart.

---

### Task 1: Line counts for every surface

**Files:** `src/files.rs`, `src/git.rs`, `src/load.rs`, `src/attach.rs`, `src/metrics/registry.rs` (regenerate `docs/metrics.md`, README block).

```rust
// git.rs: one way to ask git: `-C cwd -c core.hooksPath=/dev/null -c core.fsmonitor=false
//   --literal-pathspecs`, GIT_OPTIONAL_LOCKS=0; counts the shell-out; None unless it exits 0
pub(crate) fn ask(cwd: &Path, args: &[&str]) -> Option<Vec<u8>>;

// files.rs
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineCounts { #[default] Unread, Known, NoRepo, NoFolder }
pub struct FileStats { /* existing */ pub created: bool }       // EditResult::new_file of a Write or Edit
pub struct Files { /* existing */ pub counts: LineCounts }

/// Where a session's changes count from.
pub struct Base { root: PathBuf, commit: String }
impl Base {
    /// `since_ms`: the transcript's first line.
    pub fn of(cwd: &Path, since_ms: Option<i64>) -> Result<Base, LineCounts>;
}
/// Reads git for the session's files and applies it.
pub fn count_lines(files: &mut Files, base: &Base);
```

- **`Base::of`:** no folder → `NoFolder`. `rev-parse --show-prefix` fails → `NoRepo` (git missing altogether → `Unread`). `root` is `cwd` without as many last parts as the prefix has, so a symlinked path keeps its form. Commit: `rev-parse --verify HEAD@{<ISO>}`, else `rev-list -1 --first-parent --before=<ISO> HEAD`, else `HEAD`, else (no commit yet) the empty tree from `hash-object -t tree --stdin` with empty input.
- **`count_lines`:** only paths under `root`, 200 a call. `diff --numstat --no-renames --no-ext-diff --no-textconv -z <commit> -- <paths>`, then `ls-files -z --others --full-name -- <edited paths without a count>`. Listed there and `created` → its lines, read up to 2 MiB, a file with a NUL byte has none. Listed and not `created` → no count: git cannot say what was there before. Edited and in neither → 0 and 0. `apply_numstat` stays as it is (five tests and two rules use it) and sets `Known`.
- **`load.rs`:** `Session` keeps `git: GitLines { base, applied, read_at: Instant, lines_seen }`. `complete` reads git when the folder exists and the whole session is asked for (`n == usize::MAX`): the first time, then when the transcript grew and 5 s passed, else after 60 s. Otherwise it applies the counts it has. Reuse the `Base` until the folder or the session changes.
- **`attach.rs`:** the 5 s hook uses the same two functions; `head_commit` and `numstat` go when nothing else needs them (`uncommitted` still needs `numstat(cwd, "HEAD")`).
- Registry `file_lines`: "lines added and removed since the commit the folder was on when the session started; a file the session created and git does not track counts its lines".

**Tests** (`src/files.rs`, repositories in a temporary folder with fixed commit dates, removed on drop)

- [ ] `counts_from_the_commit_the_session_started_on`: commit one, session start, commit two changes `a.rs` by +2 −1, then +1 in the folder: `(3, 1)`. Fails today: no function; with `HEAD` as base it would be `(1, 0)`.
- [ ] `a_session_in_a_subfolder_has_counts`: cwd `repo/sub`, files `repo/sub/a.rs` and `repo/top.rs`: both counted.
- [ ] `a_new_file_git_does_not_track_counts_its_lines`: `created`, 120 lines: `(120, 0)`; not `created`: `None`; binary: `None`.
- [ ] `a_file_put_back_is_zero_not_missing`; `a_read_file_has_no_count`; `a_file_outside_the_repository_has_none_and_the_others_keep_theirs`.
- [ ] `spaces_umlauts_and_brackets_in_a_path_match`.
- [ ] `no_repository_no_folder_no_commit`: `NoRepo`, `NoFolder`, and in a repository without a commit a created file has its lines.
- [ ] `asking_git_writes_nothing`: the index's bytes and modification time are the same before and after; `diff.external` set to a script that writes a file: the file is not there.
- [ ] `load.rs`, `git_is_asked_when_the_session_grew_or_a_minute_passed`: on `GitLines::due(now, lines_seen)`: first yes; same lines after 10 s no; grown after 2 s no, after 5 s yes; same lines after 60 s yes.
- [ ] `tests/query_files.rs`, `query_has_the_line_counts_of_the_folder`: a made-up session in a real repository: `cctop query files` gives `lines_added.value`, and `query dashboard`'s work body the same sums.
- [ ] `cargo test --test query_compat` passes with **no** pin moved: the fixtures' folder exists on no machine.
- [ ] Commit `Files: line counts since the session's start, on every surface (#91)`.

### Task 2: The page object

**Files:** new `src/files_page.rs`; `src/lib.rs`, `src/files.rs`, `src/advisor/rules/token.rs`, `src/query.rs`, `src/main.rs`.

```rust
#[derive(Serialize)] pub struct FilesPage {
    pub empty: Option<&'static str>,
    pub tip: Option<FileTip>,
    pub read: Option<Section>,
    pub changed: Option<Section>,
    pub more: Option<String>,          // files in neither section nor its rest
    pub untested: Option<String>,
}
pub struct FileTip { pub names: Vec<String>, pub said: String /* " was read 6 times" */, pub why: String, pub next: String, pub button: TipButton }
pub struct Section { pub title: &'static str, pub unit: &'static str, pub note: &'static str, pub rows: Vec<Row>, pub rest: Option<String>, pub why: Option<&'static str> }
pub struct Row { pub names: Vec<String>, pub value: Option<u64>, pub share: f64, pub note: String, pub marked: bool }

pub fn page(state: &State) -> FilesPage;
pub fn names(paths: &[&str], cwd: &Path) -> Vec<Vec<String>>;                  // one pass over a suffix count
fn biggest_read(state: &State, path: &str) -> Option<(u64, usize)>;            // tokens, turn; Read by path, a one-file Bash read through Files::key_of
// files.rs: Files::resolve becomes `pub(crate) fn key_of`
// token.rs: pub(crate) enum Reread { Churn, Whole }
//           pub(crate) fn reread(files: &Files) -> Option<(&FileStats, Reread)>: A04's choice, moved out of its `fire`; the page calls it too
//           pub(crate) const REREAD_PROMPT, CHURN_PROMPT: A04's two fix prompts, moved
// query.rs: VERBS gains "files-page" (15); main.rs: QueryWhat::FilesPage, "The Files page: read most often, changed most."
```

`TipButton` is #88's, `kind: Fill`. The marked file always has a row in `read`: it replaces the fifth when it is further down. Orders: reads, then biggest read, then path; lines, then edits, then path, files without a count last. Without any count among the edited files the section is `Edits` with `why`.

**Tests** (`src/files_page.rs`; `tests_support` builds the approved drawing's session: five changed files, twelve read ones, `state.rs` read 6 times with 22k in turn 9, counts set by `apply_numstat`)

- [ ] `the_page_is_the_drawings`: tip, both sections, the rests and `3 edits are not tested yet`, field by field.
- [ ] `nothing_stands_out_leaves_the_block_out`: fixture D (a file read 6 times, no warning) has no tip and no marked row, and the table still leads with it.
- [ ] `the_page_and_the_coach_name_the_same_file`: `a04_reads` and `a04_churn`: a tip exactly when `Rereads.fire` gives advice, for the same file, over every witness and fixture and with two candidates at once; the prompt is A04's but for the path.
- [ ] `without_a_big_read_no_size_is_named`: 4,999 tokens, a cleared result, no result: no `≈`, no `took`; the other sentence stands.
- [ ] `no_repository_sorts_by_edits_and_says_why`: each `LineCounts`: unit `Edits`, no `+`, the right sentence. Fixture B: `the session's folder is gone`.
- [ ] `long_paths_keep_the_file_name`: every form ends in the file name, each is shorter than the one before.
- [ ] `two_files_with_one_name_are_told_apart`: `src/mod.rs` and `tests/mod.rs`; `a/b/c/mod.rs` and `a/x/c/mod.rs`; a file at the root; one outside the folder: no form belongs to two files.
- [ ] `every_file_is_on_the_page_or_behind_a_press`: every fixture and witness: files with a row, plus those counted in `rest` and `more`, are all files; a file without a row implies one of the three lines.
- [ ] `never_changed_is_true`: an IDE edit, a command's edit, a git difference: no `never changed`.
- [ ] `a_document_is_no_untested_edit`, `one_edit_is_singular`, `empty_state`.
- [ ] `the_page_does_not_move_with_the_clock`: `tests/clock_steps.rs` reads the new verb through `VERBS` and needs no `clock::FIELDS` entry.
- [ ] The verb lists in `tests/{serve,query_round}.rs` gain `files-page`; pins and shapes do not move.
- [ ] Commit `Files: a page with what was read too often and what changed (#91)`.

### Task 3: `cctop run` draws it

**Files:** new `src/ui/files_page.rs`; `src/ui/mod.rs`, `src/ui/panels/files.rs`, `src/ui/state.rs`, `src/ui/coach_page.rs` (`wrap` becomes `pub(super)`), `src/app.rs`, `src/ask.rs`.

```rust
pub struct Layout { pub form: Form, pub t: usize, pub n: usize, pub v: usize, pub b: usize, pub note: bool, pub words: usize }
pub fn layout(p: &FilesPage, columns: u16) -> Layout;
pub fn name(names: &[String], w: usize) -> String;
pub fn page_rows<'a>(t: &Theme, p: &FilesPage, columns: u16) -> Vec<Line<'a>>;               // no button, no ›
pub fn page_rows_in<'a>(t: &Theme, p: &FilesPage, columns: u16, height: usize) -> Vec<Line<'a>>;  // blank rows go first
// state.rs: pub struct FilesUi { pub every: bool, pub top: usize }
```

The panel keeps its frame and summary. `e` opens today's table with its commit line and `s`; `j`/`k` move it when it is longer than the screen; `Esc` returns to the page, then closes. Opening `7` starts on the page. The panel's footer gains `e every file` or `Esc files`. `a` on this panel drafts the tip's prompt when there is one, so keys and button do the same.

**Tests**

- [ ] `layout_fits_every_width`: 1 to 300, with and without a tip: marker, columns and gaps are at most `t`; `words + 3 + t <= inner`; the four checks under Geometry.
- [ ] `files_page_snapshots` at 46, 50, 62, 80, 105, 190: `drawing`, `edits` (no repository), `long` (deep paths and namesakes), `calm` (nothing stands out), `b`, `empty`. No row wider than its width. It writes `tests/pane/fixtures/files-rows.json` with `CCTOP_PINS_UPDATE=1`, as `coach_page_snapshots` does. Look at `drawing_62` beside `files-1.png`.
- [ ] `the_page_fits_30_rows`: every session at 60 to 99 columns: rows plus button row, its line and the view bar are at most 30.
- [ ] `bars_are_in_proportion`: the largest fills `b`, a third of it a third, 1 of 1,000 one cell.
- [ ] `the_page_reads_without_colour`: `mono`: `◆`, the numbers, `+` and `−` are there, and the number of `▆` in a row is the filled part only; ASCII caps: every character is ASCII.
- [ ] `the_words_are_readable`: `warn`, `dim`, `accent`, `fg` as shown have 4.5:1 in both palettes, truecolor and 256 colours (copy the coach page's test).
- [ ] `e_opens_every_file_and_esc_comes_back` (`app.rs`); 200 files in 20 rows: `j` reaches the last one.
- [ ] The three tests in `panels/files.rs` press `e` first; their assertions stay.
- [ ] Commit `Run: the Files panel opens on its page, e lists every file (#91)`.

### Task 4: The pane draws it

**Files:** new `plugin/hooks/views/files-page.tsx`; `files.tsx`, `index.ts`, `band.tsx` (press row), `coach-page.tsx` (`wrap` exported), `model.ts`, `pane.tsx`.

```ts
export function filesPageOf(answer: unknown): FilesPage | null;     // null: an older cctop, or no answer yet
export function filesLayout(p: FilesPage, columns: number): FilesLayout;
export function renderFilesPage(p: FilesPage, columns: number, input: FilesPageInput): RenderElement;
// input: { el: CoachElements, palette, filled, height, isMono, actions?: { fill(text), every() } }
// model.ts
QUERY_VERBS: 'files-page' before 'files'
OPTIONAL_VERBS = ['files-page']                    // unsupportedVerbs leaves these out
filesBody: 'page' | 'every'                         // 'drawn'; action { type: 'files.body', body }
// ViewActions gains files: { fill, every, page }
```

- `renderFiles`: binary missing and a failed `files` stay as they are. With a page and `filesBody === 'page'` the page, else `backRow('every file', 'files', …)` above today's table. Without a page the table alone.
- The last table row is `81 more files: cctop query files` when the cap of `MAX_ROWS` cuts the list.
- Counted lines are keyed Buttons over the whole row, `›` in its last cell, plain text without actions. The tip's button is `buttonRows` with one entry. Fills go through `fillPrompt`: an empty box only, never sent; `FILLED` stands while `coachFilled` is this prompt.
- `openPane`, `selectView('files')` and `/clear` set `filesBody: 'page'`.
- Colours from `PALETTES[palette]`. `isMono`: `$.env.get("NO_COLOR")` is not empty, read where the other variables are (`pane.tsx:865`).
- Row keys are metric ids: `file_rereads` (tip), `file_touches`, `file_lines`, `coach_rework` (untested).

**Tests** (`tests/pane/files-page.test.ts`)

- [ ] `the page is the TUI's, row for row` for every entry of `files-rows.json`, after the button row, the row after it and a trailing `›` are taken out.
- [ ] `the button fills the box and never sends`: one press, one `fill` with the tip's prompt, no submit; a draft is kept; its label has no letter and no hotkey.
- [ ] `every file is one press away`: each counted line opens the table with all files, `0: files` returns; checked on `files-page-b.json` against `files-b.json`; 1,000 files: the last row names the rest.
- [ ] `under 60, stacked, beside from 100`: 20 to 200 columns: no row wider than the pane; 59, 60, 99, 100 change the form; without a tip 100 is stacked.
- [ ] `nothing stands out`: no button, the tables on top. `empty state`: the one sentence, no header, no press.
- [ ] `an older cctop keeps its table`: help without the verb: today's rows, and no `files-page:` line under the pane. `views.test.ts` runs without a page and its assertions stay.
- [ ] `the wanted verbs have the page`: engine want and polled round; an unchanged page draws nothing (`quiet.test.ts`).
- [ ] `without colours the rest of a bar is blank`; every `Text` colour is one of the palette's, in dark and in light.
- [ ] Verb lists in the pane tests that spell them out gain the verb only where the test is about the current binary.
- [ ] `npm run typecheck`, `claude plugin validate --strict ./plugin`, `npm test`. Commit `Pane: the Files view says what was read too often, then what changed (#91)`.

### Task 5: Fixtures, harness, docs, live checks

- [ ] `scripts/pane-fixtures.sh`: `files-page` in the verb loop; regenerate all sets; add the names to `QUERY_FIXTURES`.
- [ ] New `scripts/files-session.py <folder>`: a repository in `<folder>` with one commit, the drawing's files changed in it, and `session.jsonl` whose `cwd` is that folder and whose times follow the commit; `--passed-test` prints a passed run to append. No recorded text.
- [ ] `scripts/pane_e2e.py files`, at 62 columns in 40 rows, 80 and 105, one pane at a time: `src/state.rs was read 6 times`, both sections and the untested line are on screen; `+142  −38` is what `cctop query files-page` and `git diff --numstat` say; a click on the button puts the prompt in the box and nothing in Claude Code's transcript; a click on `8 more files` shows all files, `0: files` returns; a line written into a changed file plus the appended test run change the count and take the untested line away. The index's bytes are unchanged at the end. The folder is removed. Add it to `make check-pane`.
- [ ] `check_theme` reads the Files view as well.
- [ ] `docs/query.md` (the verb, the base of the counts), `docs/serve.md` if it lists verbs, `plugin/README.md` and `README.md` (view table, panel 7, `e`), `plugin/skills/cctop-insights/SKILL.md`, `scripts/build-guide.py`, `CLAUDE.md` (the twins, the rows pin). `make site`, and look at the pictures.
- [ ] `docs/verification/pane.md`, items 84 to 89 (iTerm2, Ghostty, kitty, WezTerm, Terminal.app, VS Code panel), each `Result: pending`: about 62 and 105 columns, dark and light, in a repository and outside one; the bars have no seams, the rest of a bar is visible but quiet, the button fills and does not send, a counted line opens all files.
- [ ] Commits `Harness: the Files page in the real pane (#91)`, `Docs: the Files page, a live check per terminal (#91)`, `Site: the Files page (#91)`.

### Task 6: Prove it

Under `caffeinate -s -i`, one after the other:

```
make check && npm run typecheck && npm test
cargo build --release
claude plugin validate --strict ./plugin
python3 scripts/pane_e2e.py check
python3 scripts/pane_e2e.py files
python3 scripts/pane_e2e.py coach
python3 scripts/pane_e2e.py theme
python3 scripts/pane_e2e.py quiet
python3 scripts/pane_e2e.py shot <scratch folder>
```

Put the picture at 62 columns beside `files-1.png`. Pair the new plugin with a `cctop` built from `1c77407` (the table, no extra line) and the old plugin with the new `cctop` (the table, now with line counts). `make check-contract` is red here while the installed `claude` is newer or older than the d.ts; say so, do not regenerate. Measure what git adds: CPU of `cctop serve` over 60 s idle on a session in this repository, before and after.

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| No repository, long paths, two files with one name, nothing stands out | `no_repository_sorts_by_edits_and_says_why`, `no_repository_no_folder_no_commit`, `long_paths_keep_the_file_name`, `two_files_with_one_name_are_told_apart`, `nothing_stands_out_leaves_the_block_out`, and the snapshots `edits`, `long`, `calm` on both sides |
| Every file one press away | `every_file_is_on_the_page_or_behind_a_press`, pane `every file is one press away`, `e_opens_every_file_and_esc_comes_back`, the harness click. Past 119 files the pane's table ends with a line naming the command; the TUI's scrolls |
| Fits at 62; under 60; 100 and up | `layout_fits_every_width`, `files_page_snapshots`, pane `under 60, stacked, beside from 100` |
| Empty state | `empty_state`, snapshot `empty`, pane `empty state` |
| Same words and numbers in TUI, pane, `cctop query` | pane `the page is the TUI's, row for row`, `query_has_the_line_counts_of_the_folder`, the harness's comparison with `cctop query files-page` |
| Dark and light, no meaning by colour alone | `the_words_are_readable`, `the_page_reads_without_colour`, pane `without colours the rest of a bar is blank`, `pane_e2e.py theme` |
| `make check-pane` passes, a live check per terminal pending | Task 6; items 84 to 89 |

**Not proven by this plan:** the look in a real terminal (the pending items), 2.1.332 in a real pane, Linux and CI, repositories with SHA-256 objects, a rebase during the session (the base stays the commit from before it, so rebased upstream changes to the session's files are counted too).
