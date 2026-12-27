# A plan test keeps its plan - 27 December 2026

- **What was wrong**: `plan_heap_fetches_lossy_bitmap_worker_shortfall_and_never_executed_jumps_work_against_live_postgresql`
  failed once on GitHub although the code was fine. It wants a parallel plan over
  `pg_attribute`. The other tests make and drop many tables there. After autovacuum has
  cleaned that up, PostgreSQL takes an index instead.
- **What changed**: that one query runs with the index plans switched off. QA found the same
  query in two more plan tests, and they do the same now.
- **Verification**: 400 tables made and dropped, then `VACUUM ANALYZE pg_attribute`, turned the
  plan into an index scan on PostgreSQL 18 and 14. With the change it stayed parallel on
  both. The rest is in the pull request.
