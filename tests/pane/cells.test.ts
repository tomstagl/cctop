import { test } from 'node:test';
import assert from 'node:assert/strict';
import { characters, clip, clipStart, padCells, splitCells, width } from '../../plugin/hooks/cells';
import { fit } from '../../plugin/hooks/views/frame';
import { fixture } from './fixture';

// The samples src/cells.rs checks too: both sides measure the same.
test('a double-width character takes two cells, as in the TUI', () => {
  for (const [text, cells] of fixture<[string, number][]>('cells')) assert.equal(width(text), cells, JSON.stringify(text));
});

test('a cut never splits a character, and cuts where the TUI does', () => {
  assert.equal(clip('設定ファイル.rs', 8), '設定フ…');
  assert.equal(clip('設定ファイル.rs', 7), '設定フ…');
  assert.equal(clip('設定ファイル.rs', 15), '設定ファイル.rs');
  assert.equal(clipStart('設定ファイル.rs', 8), '…イル.rs');
  assert.equal(clipStart('設定ファイル.rs', 7), '…ル.rs');
  assert.equal(clip('a👩‍👩‍👧b', 3), 'a…');
  assert.deepEqual(splitCells('漢字', 3), ['漢', '字']);
  assert.equal(padCells('漢', 4), '漢  ');
  assert.equal(padCells('漢', 4, true), '  漢');
  assert.deepEqual(characters('e\u0301a'), ['e\u0301', 'a']);
  for (const text of ['設定ファイル.rs', 'a👩‍👩‍👧b🇦🇹c', 'plain.rs', '≈12 · …']) {
    for (let cells = 1; cells < 20; cells++) {
      assert.ok(width(clip(text, cells)) <= cells, `${text} at ${cells}`);
      assert.ok(width(clipStart(text, cells)) <= cells, `${text} at ${cells}`);
    }
  }
});

test('a row is as wide as asked, whatever stands at its cut', () => {
  const rows = [[{ text: '設定ファイル.rs は長い' }], [{ text: 'a' }, { text: '設定ファイル', dim: true }, { text: 'b' }], [{ text: 'cut 設定…' }, { text: 'more' }]];
  for (const row of rows) {
    for (let cells = 1; cells < 30; cells++) assert.equal(fit(row, cells).reduce((n, s) => n + width(s.text), 0), cells, `${JSON.stringify(row)} at ${cells}`);
  }
});
