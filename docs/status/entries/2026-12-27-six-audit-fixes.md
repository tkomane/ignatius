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
- **Still open**: a role named "PUBLIC", in capitals, reads as everyone in the policy
  script. The other findings of the audit are not checked yet.
- **Verification**: recorded in the pull request.
