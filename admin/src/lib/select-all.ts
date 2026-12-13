// Paging for Supabase reads. Lives apart from data.ts (which is server-only and
// talks to Supabase) so the paging logic can be unit tested on its own.

/**
 * Rows asked for per request. Supabase caps every response at the project's
 * `max_rows` (1000 by default) whatever `.limit()` says, and it truncates
 * silently — a normal 200 with fewer rows. `getInstalls` used to ask for
 * `.limit(10000)`, get exactly 1000 back, and the dashboard reported 1000
 * installs while the table held more. Anything that can outgrow one page goes
 * through `selectAll` instead.
 */
export const PAGE_SIZE = 1000;

/**
 * Refuse rather than truncate past this many rows. It only exists so a runaway
 * table cannot turn one render into hundreds of parallel requests; hitting it
 * surfaces as an error on the page, never as a number quietly clipped to the
 * cap — that silent under-report is exactly what `selectAll` removes.
 */
export const MAX_ROWS = 50_000;

export type QueryError = { message: string; code?: string };

export type PageResult = {
  data: unknown[] | null;
  error: QueryError | null;
  count: number | null;
};

/**
 * Fetch every row a query matches, one page at a time.
 *
 * `page(from, to, withCount)` builds the query fresh, ends it with
 * `.range(from, to)`, and passes `{ count: "exact" }` to `.select()` when
 * `withCount` is set. Only the first page asks for the count; the rest go out
 * in parallel once the total is known, so any table size costs two round trips
 * rather than one per page. The step is whatever the first page actually
 * returned, which keeps this correct on a project whose `max_rows` is set
 * below PAGE_SIZE.
 *
 * The query MUST be ordered on keys that never change, with new rows sorting
 * last (an ascending identity id, or creation time plus a unique tiebreaker).
 * The pages are separate requests: ordering on something that moves —
 * `last_seen`, or anything newest-first — lets a row written mid-fetch shift
 * the page boundaries, duplicating or skipping rows. Callers restore their
 * display order after the fetch.
 */
export async function selectAll<T>(
  page: (from: number, to: number, withCount: boolean) => PromiseLike<PageResult>
): Promise<{ data: T[]; error: QueryError | null }> {
  const first = await page(0, PAGE_SIZE - 1, true);
  if (first.error) return { data: [], error: first.error };

  const rows = (first.data ?? []) as T[];
  const total = first.count ?? rows.length;

  if (total > MAX_ROWS) {
    return {
      data: [],
      error: {
        message: `${total} rows match, over the ${MAX_ROWS}-row cap in selectAll — aggregate this query in SQL or raise MAX_ROWS.`,
      },
    };
  }

  const step = rows.length;
  if (step === 0 || step >= total) return { data: rows, error: null };

  const pending: PromiseLike<PageResult>[] = [];
  for (let from = step; from < total; from += step) {
    pending.push(page(from, from + step - 1, false));
  }

  for (const res of await Promise.all(pending)) {
    if (res.error) return { data: [], error: res.error };
    rows.push(...((res.data ?? []) as T[]));
  }

  return { data: rows, error: null };
}
