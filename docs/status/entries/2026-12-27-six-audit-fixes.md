# Six faults from a code audit are fixed - 27 December 2026

- **What was wrong**: a read of the code on 25 December 2026 named six faults that
  0.1.0-rc.1 has too. Four could mislead or harm: `snapshot check` said "NO DRIFT" after
  comparing only 500 tables, the generated `ALTER SYSTEM` wrote a list as one name, which
  can stop a server from starting, the lock tree grew out of hand with a long queue, and
  the reviewed row-level security script did not quote role names. Two were about display:
  part of an unquoted password could stay visible, and `plan-diff` for one query did not
  escape names.
- **What changed**: each is fixed at its cause, with a test. `snapshot check` exits with 1
  for a comparison that is not complete, unless `--fail-on never` is given.
- **Found in QA and fixed too**: `ALTER SYSTEM SET` with an empty list also stops a
  server, so the statement for an empty list is `ALTER SYSTEM RESET`. Two more settings
  are such lists, `output_plugin_libraries` and `oauth_validator_libraries`. A password
  that a shell or JSON quotes in parts could still show in part. The advice for an
  incomplete comparison led to false "dropped" findings. A role named "PUBLIC" read as
  everyone in the policy script.
- **Still open**: when a snapshot is cut off, an object beyond the limit can look dropped
  or added. The report says so. The other findings of the audit are not checked yet.
- **Verification**: recorded in the pull request.
