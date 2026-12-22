// The pane's chart boxes, Rust against the pane (#77). `cctop query
// --columns N` draws every chart at the box Rust computes for it
// (src/pane_draw.rs); the pane takes such a drawing only when it is for the
// box it draws itself, so these must be equal for every fixture and width,
// else the pane falls back to its wasm. tests/pane_boxes.rs writes the pin:
// the overview, the boxes and the picture plans Rust computes.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { imagePlan } from '../../plugin/hooks/charts';
import { overviewOf, pictureJobs } from '../../plugin/hooks/views/overview-charts';
import { fixture } from './fixture';

export type PinBox = { key: string; cols: number; rows: number; widest: number; cells_only: boolean; sha256: string; sha256_light: string };
export type PinEntry = { fixture: string; columns: number; overview: number; boxes: PinBox[]; plan: Record<string, string[]> };
export type Pin = { overviews: unknown[]; entries: PinEntry[] };

export const pin = fixture<Pin>('pane-boxes');

const jobsOf = (e: PinEntry) => {
  const o = overviewOf(pin.overviews[e.overview]);
  assert.ok(o, `${e.fixture} at ${e.columns}: no overview`);
  return pictureJobs(o, e.columns);
};

test('Rust gives every chart the box pictureJobs gives it, for every fixture and width', () => {
  assert.ok(pin.entries.length >= 40);
  for (const e of pin.entries) {
    const got = jobsOf(e).map((job) => ({ key: job.key, cols: job.cols, rows: job.rows, widest: job.widest ?? job.cols, cells_only: job.cells }));
    const want = e.boxes.map(({ sha256: _dark, sha256_light: _light, ...rest }) => rest);
    assert.deepEqual(got, want, `${e.fixture} at ${e.columns} columns`);
  }
});

test('Rust plans the same pictures as imagePlan for every cell size', () => {
  for (const e of pin.entries) {
    const jobs = jobsOf(e);
    for (const [size, keys] of Object.entries(e.plan)) {
      const [w, h] = size.split('x').map(Number);
      assert.deepEqual([...imagePlan(jobs, 'image', { w: w ?? 16, h: h ?? 32 })], keys, `${e.fixture} at ${e.columns} columns, ${size}`);
    }
  }
});

test('the pin covers the sparkline, both forms, the countdown and a capped turn axis', () => {
  assert.ok(pin.entries.some((e) => e.columns < 60));
  assert.ok(pin.entries.some((e) => e.columns >= 60 && e.columns < 100));
  assert.ok(pin.entries.some((e) => e.columns >= 100));
  assert.ok(pin.entries.some((e) => e.boxes.some((b) => b.key === 'chart-cache-bar')), 'a warm cache with its countdown');
  const long = pin.entries.filter((e) => e.fixture === 'long').map((e) => overviewOf(pin.overviews[e.overview]));
  assert.ok(long.some((o) => o?.charts.some((c) => c.label?.startsWith('last ') === true)), 'the long fixture shows `last N turns`');
  // Some plan leaves a box out: the budget is exercised, not only filled.
  assert.ok(pin.entries.some((e) => (e.plan['16x32'] ?? []).length > 0 && (e.plan['16x32'] ?? []).length < e.boxes.filter((b) => !b.cells_only).length));
});
