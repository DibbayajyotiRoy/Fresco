import { defineCloudflareConfig } from "@opennextjs/cloudflare";
import kvIncrementalCache from "@opennextjs/cloudflare/overrides/incremental-cache/kv-incremental-cache";
import memoryQueue from "@opennextjs/cloudflare/overrides/queue/memory-queue";

// The queue is what actually revalidates ISR pages: without it a stale page
// (e.g. the hourly telemetry numbers, `revalidate: 3600` in lib/cohort.ts)
// is served from KV forever. memoryQueue revalidates through the
// WORKER_SELF_REFERENCE service binding in wrangler.jsonc.
export default defineCloudflareConfig({
  incrementalCache: kvIncrementalCache,
  queue: memoryQueue,
});
