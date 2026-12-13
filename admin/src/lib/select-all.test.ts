import assert from "node:assert/strict";
import { test } from "node:test";

import { PAGE_SIZE, selectAll, type PageResult } from "./select-all.ts";

/**
 * A table behind a Supabase-like API: whatever range a caller asks for, a
 * response never holds more than `cap` rows (the project's `max_rows`), and
 * the cut is silent — a normal answer, just shorter.
 */
function fakeTable(rows: number[], cap = PAGE_SIZE) {
  let requests = 0;
  const page = (from: number, to: number, withCount: boolean): Promise<PageResult> => {
    requests += 1;
    const end = Math.min(to + 1, from + cap);
    return Promise.resolve({
      data: rows.slice(from, end),
      error: null,
      count: withCount ? rows.length : null,
    });
  };
  return { page, requests: () => requests };
}

const range = (n: number) => Array.from({ length: n }, (_, i) => i);

test("the old query shape loses the newest rows past the cap", async () => {
  // Documents the bug: `.limit(5000)` on a 1000-row-capped API. The support
  // inbox used this, so threads whose messages were all recent looked empty.
  const answer = await fakeTable(range(1076)).page(0, 4999, false);
  assert.equal(answer.data?.length, 1000);
  assert.equal(answer.data?.at(-1), 999); // rows 1000..1075 never arrive
});

test("selectAll returns every row when the table is past the cap", async () => {
  const rows = range(1076); // the support_messages count that exposed this
  const { data, error } = await selectAll<number>(fakeTable(rows).page);
  assert.equal(error, null);
  assert.deepEqual(data, rows); // all of them, once each, in order
});

test("selectAll spans many pages in two rounds of requests", async () => {
  const rows = range(4321);
  const table = fakeTable(rows);
  const { data, error } = await selectAll<number>(table.page);
  assert.equal(error, null);
  assert.deepEqual(data, rows);
  assert.equal(table.requests(), 5); // first page, then four more in parallel
});

test("selectAll follows a smaller max_rows than PAGE_SIZE", async () => {
  const rows = range(2500);
  const { data, error } = await selectAll<number>(fakeTable(rows, 400).page);
  assert.equal(error, null);
  assert.deepEqual(data, rows);
});

test("selectAll: an empty table and a single page", async () => {
  assert.deepEqual((await selectAll<number>(fakeTable([]).page)).data, []);
  const few = range(7);
  assert.deepEqual((await selectAll<number>(fakeTable(few).page)).data, few);
});

test("selectAll surfaces a failing page instead of returning partial rows", async () => {
  const ok = fakeTable(range(2200)).page;
  const page = (from: number, to: number, withCount: boolean) =>
    from === 1000
      ? Promise.resolve({ data: null, error: { message: "boom" }, count: null })
      : ok(from, to, withCount);
  const { data, error } = await selectAll<number>(page);
  assert.equal(error?.message, "boom");
  assert.deepEqual(data, []);
});
