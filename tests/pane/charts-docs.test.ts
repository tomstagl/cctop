import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { chartsChoice, IMAGE_SOURCE_LIMIT, ITERM_PICTURES, needsProbe, type ChartsEnv } from '../../plugin/hooks/charts';

// #74: what README.md, plugin/README.md and the PRD (US-006, FR-4) say about
// pictures and cells is checked against chartsChoice, so the docs cannot
// drift from the behaviour unnoticed.
const repo = join(__dirname, '..', '..', '..');
const read = (path: string): string => readFileSync(join(repo, path), 'utf8');

/** The paragraph that starts with this bold heading. */
function paragraph(doc: string, heading: string): string {
  const line = doc.split('\n').find((l) => l.startsWith(`**${heading}**`));
  assert.ok(line, `no paragraph headed "${heading}"`);
  return line;
}

/** Every terminal a README names as cells, and an environment it runs with. */
const CELL_NAMED: Record<string, ChartsEnv> = {
  WezTerm: { termProgram: 'WezTerm', term: 'xterm-256color' },
  Alacritty: { term: 'alacritty' },
  Warp: { termProgram: 'WarpTerminal', term: 'xterm-256color' },
  Zed: { termProgram: 'zed', term: 'xterm-256color' },
  JetBrains: { term: 'xterm-256color' },
  'Windows Terminal': { term: 'xterm-256color' },
  'Terminal.app': { termProgram: 'Apple_Terminal', term: 'xterm-256color' },
  'the VS Code terminal': { termProgram: 'vscode', term: 'xterm-256color' },
};

const READMES: [string, string][] = [
  ['README.md', 'Which terminals show pictures.'],
  ['plugin/README.md', 'Pictures or cells.'],
];

for (const [path, heading] of READMES) {
  test(`${path}: the pictures paragraph matches chartsChoice`, () => {
    const text = paragraph(read(path), heading);
    const mode = (env: ChartsEnv): string => chartsChoice(env, 'unknown').mode;

    // Pictures: kitty and Ghostty, local iTerm2 while the switch is on.
    assert.match(text, /kitty and Ghostty/);
    assert.equal(mode({ kitty: true }), 'image');
    assert.equal(mode({ termProgram: 'ghostty', term: 'xterm-ghostty' }), 'image');
    assert.equal(text.includes('iTerm2 3.5+ until the finer cell charts ship'), ITERM_PICTURES, 'iTerm2 is named as pictures exactly while ITERM_PICTURES is on');
    assert.equal(mode({ termProgram: 'iTerm.app', term: 'xterm-256color' }), ITERM_PICTURES ? 'image' : 'cells');
    assert.match(text, /`CCTOP_PANE_CHARTS=image` keeps pictures/);
    assert.equal(chartsChoice({ override: 'image', termProgram: 'iTerm.app' }, 'unknown', { itermPictures: false }).mode, 'image');
    assert.match(text, /iTerm2 over SSH gets cells/);
    assert.equal(mode({ term: 'xterm-256color' }), 'cells');

    // tmux: only kitty, with passthrough and focus events.
    assert.match(text, /Inside tmux only kitty/);
    assert.match(text, /`set -g allow-passthrough on` and `set -g focus-events on`/);
    assert.equal(mode({ tmux: true, kitty: true, termProgram: 'tmux' }), 'image');
    assert.equal(chartsChoice({ tmux: true, kitty: true }, 'denied').mode, 'cells');
    assert.equal(mode({ tmux: true, termProgram: 'tmux', term: 'tmux-256color' }), 'cells');
    assert.match(text, /zellij, GNU screen, tmux from any other terminal/);
    assert.equal(mode({ zellij: true, kitty: true }), 'cells');
    assert.equal(mode({ screen: true, kitty: true }), 'cells');

    // Every other terminal: exactly the named list, each cells, nothing tried.
    const list = /every other terminal \(([^)]*)\)/.exec(text);
    assert.ok(list, 'the list of cell terminals');
    const named = list[1]!.split(', ');
    assert.deepEqual([...named].sort(), Object.keys(CELL_NAMED).sort(), 'the README names these terminals as cells');
    for (const name of named) {
      const env = CELL_NAMED[name]!;
      assert.equal(mode(env), 'cells', `${name} gets cells`);
      // A terminal that sets TERM_PROGRAM or its own TERM says what it is: started from a kitty shell, the inherited variable changes nothing.
      // Unless only the generic xterm-256color is left to tell (JetBrains, Windows Terminal): a kitty set to that TERM looks the same.
      if (env.termProgram !== undefined || env.term !== 'xterm-256color') assert.equal(mode({ ...env, kitty: true }), 'cells', `${name} started from kitty gets cells`);
      assert.equal(needsProbe({ env, probe: 'unknown', wasm: 'ok' }), false, `nothing is tried in ${name}`);
    }
    assert.match(text, /from the first frame/);
    assert.match(text, /nothing is tried first/);

    // The limits and the switches.
    assert.equal(IMAGE_SOURCE_LIMIT, 2 * 1024 * 1024);
    assert.match(text, /Claude Code takes at most 2 MiB of pictures in one pane/);
    assert.match(text, /up to 190 columns wide/);
    assert.match(text, /`CCTOP_PANE_CHARTS=image\|cells` forces one/);
    assert.match(text, /charts = "auto" \| "image" \| "cells"/);
    assert.equal(chartsChoice({ override: 'cells', kitty: true }, 'unknown').mode, 'cells');
    assert.equal(chartsChoice({ override: 'auto', config: 'cells', kitty: true }, 'unknown').why, 'config', 'auto passes on to the config');
    assert.equal(chartsChoice({ override: 'image', config: 'cells' }, 'unknown').why, 'override', 'the variable wins');
  });
}

test('the PRD: US-006 decision order and FR-4 say what chartsChoice does', () => {
  const prd = read('tasks/prd-cctop-mod-pane.md');
  const us006 = prd.slice(prd.indexOf('### US-006'), prd.indexOf('### US-007'));
  assert.ok(us006.length > 0, 'US-006 is in the PRD');
  const steps = [
    '  1. `$.env.get("CCTOP_PANE_CHARTS")` = `image` | `cells`.',
    '  2. `[pane] charts` from `cctop query config`.',
    "  3. Multiplexers: `ZELLIJ` or `STY` set → cells (both pass the outer terminal's variables on). `TMUX` set → cells, unless `KITTY_WINDOW_ID` is set too → image.",
    '  4. The terminal allowlist, by what the terminal that runs sets for its children: `TERM=xterm-kitty` (kitty, also over SSH) or `TERM=xterm-ghostty` (Ghostty) → image; Apple_Terminal or vscode in `TERM_PROGRAM` → cells; `KITTY_WINDOW_ID` → image only where no `TERM_PROGRAM` or `TERM` (`alacritty`, `foot`, `wezterm`) names another terminal (a kitty variable inherited from a parent shell, as in `code .` or `zed .` from kitty, changes nothing); `TERM_PROGRAM=ghostty` → image; local iTerm2 (`TERM_PROGRAM=iTerm.app`) → image while `ITERM_PICTURES` is on. Unknown → cells; nothing is tried.',
    '  5. Inside tmux only, a 1-cell probe picture: a `{ deny }` naming the alt switches to cells.',
  ];
  for (const step of steps) assert.ok(us006.includes(`${step}\n`), `US-006 says: ${step}`);
  assert.match(
    prd,
    /^- FR-4: The pane must choose picture or cells by override, then config, then multiplexers, then the terminal allowlist; a probe only inside tmux\.$/m,
  );

  // What those lines claim, step by step.
  const why = (env: ChartsEnv, probe: 'unknown' | 'denied' = 'unknown') => chartsChoice(env, probe);
  assert.deepEqual(why({ override: 'image', config: 'cells', zellij: true }), { mode: 'image', why: 'override' }, 'step 1');
  assert.deepEqual(why({ config: 'cells', kitty: true }), { mode: 'cells', why: 'config' }, 'step 2');
  assert.deepEqual(why({ zellij: true, kitty: true }), { mode: 'cells', why: 'multiplexer' }, 'step 3, ZELLIJ');
  assert.deepEqual(why({ screen: true, kitty: true }), { mode: 'cells', why: 'multiplexer' }, 'step 3, STY');
  assert.deepEqual(why({ tmux: true }), { mode: 'cells', why: 'multiplexer' }, 'step 3, TMUX');
  assert.deepEqual(why({ tmux: true, kitty: true }), { mode: 'image', why: 'terminal' }, 'step 3, TMUX and KITTY_WINDOW_ID');
  for (const termProgram of ['Apple_Terminal', 'vscode']) {
    assert.deepEqual(why({ termProgram, kitty: true, term: 'xterm-256color' }), { mode: 'cells', why: 'terminal' }, `step 4, ${termProgram} beats an inherited KITTY_WINDOW_ID`);
    assert.deepEqual(why({ termProgram, kitty: true, term: 'xterm-kitty' }), { mode: 'image', why: 'terminal' }, `step 4, TERM=xterm-kitty beats an inherited ${termProgram}`);
    assert.deepEqual(why({ termProgram, term: 'xterm-ghostty' }), { mode: 'image', why: 'terminal' }, `step 4, TERM=xterm-ghostty beats an inherited ${termProgram}`);
  }
  for (const termProgram of ['WezTerm', 'zed', 'WarpTerminal']) {
    assert.deepEqual(why({ termProgram, kitty: true, term: 'xterm-256color' }), { mode: 'cells', why: 'unknown' }, `step 4, ${termProgram} from kitty: the inherited variable changes nothing`);
  }
  assert.deepEqual(why({ kitty: true }), { mode: 'image', why: 'terminal' }, 'step 4, KITTY_WINDOW_ID');
  assert.deepEqual(why({ term: 'xterm-kitty' }), { mode: 'image', why: 'terminal' }, 'step 4, TERM=xterm-kitty');
  assert.deepEqual(why({ termProgram: 'ghostty' }), { mode: 'image', why: 'terminal' }, 'step 4, TERM_PROGRAM=ghostty');
  assert.deepEqual(why({ term: 'xterm-ghostty' }), { mode: 'image', why: 'terminal' }, 'step 4, TERM=xterm-ghostty');
  assert.equal(chartsChoice({ termProgram: 'iTerm.app' }, 'unknown', { itermPictures: true }).mode, 'image', 'step 4, iTerm2 switch on');
  assert.equal(chartsChoice({ termProgram: 'iTerm.app' }, 'unknown', { itermPictures: false }).mode, 'cells', 'step 4, iTerm2 switch off');
  assert.deepEqual(why({ termProgram: 'WezTerm' }, 'unknown'), { mode: 'cells', why: 'unknown' }, 'step 4, unknown');
  assert.equal(needsProbe({ env: { termProgram: 'WezTerm' }, probe: 'unknown', wasm: 'ok' }), false, 'step 4, nothing is tried');
  assert.equal(needsProbe({ env: { kitty: true }, probe: 'unknown', wasm: 'ok' }), false, 'step 5, no probe outside tmux');
  assert.equal(needsProbe({ env: { tmux: true, kitty: true }, probe: 'unknown', wasm: 'ok' }), true, 'step 5, a probe inside tmux');
  assert.deepEqual(why({ tmux: true, kitty: true }, 'denied'), { mode: 'cells', why: 'probe' }, 'step 5, a deny switches to cells');
});
