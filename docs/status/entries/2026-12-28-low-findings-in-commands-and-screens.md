# Low findings in the commands and screens - 28 December 2026

- **What this is**: 37 low-severity claims from a reading of the code, and two found
  later, each checked against the current code and, where it is about PostgreSQL, against
  a server. The ones that lose data, give a wrong answer or say something false are fixed.
  The changelog names each. The rest is listed below.
- **Grants**: `information_schema.role_table_grants` shows a role only the grants it gave
  or got. The audit now reads `pg_class.relacl`, which every role can. For a superuser the
  answer is the same as before on PostgreSQL 14 and 18, checked with grants to `PUBLIC`,
  grants with the grant option, an owner's own rights, members of the owner, views,
  partitioned and foreign tables. As before it covers neither grants on columns, nor
  materialized views, nor `MAINTAIN`.
- **`search_path`**: `options=-csearch_path=Sales` meant `sales`, as on the server, but
  `?search_path=Sales`, `--search-path` and a profile meant `"Sales"`. All of them follow
  the server now. A profile that relied on the old reading needs quotes.
- **`.pgpass`**: psql 18.7 signs in with a password that ends in a space. So does Ignatius.
- **Pub/sub**: the list of channels comes from `pg_listening_channels()`. What `c` clears is
  gone before the next key is handled, so an `r` right after it cannot show it again.
- **This closes** two open points of the
  [entry on numbers, names and limits](2026-12-28-numbers-names-and-limits.md): the grants
  that a plain role sees, and the channels that are still listened to.
- **Still open**, without harm to data:
  - Row jump reads `1,2,3` as 123.
  - `ignatius browse --table 'a"b"'` joins the parts instead of refusing them.
  - A draft from a results filter compares a value without letters as its type does: `1`
    also finds `1.0`, which the filter does not. For `json` and `point` PostgreSQL refuses
    such a comparison.
  - The size of a log is checked only when Ignatius starts. The page on logs says so now.
  - The verdict of a plan comparison does not count a spill on an added node by itself. The
    total of temporary blocks decides.
  - A test for messages of an old connection cannot fail in its second half.
- **Not run on Windows**: a report replaces an earlier one with one rename there too. The
  old report was removed first, so a failed rename lost both.
- **Checked by**: tests beside each change, `tests/report_unknowns_contract.rs`,
  `tests/terminal_sql_contract.rs` and `tests/cli_contract.rs` on PostgreSQL 14 and 18.
