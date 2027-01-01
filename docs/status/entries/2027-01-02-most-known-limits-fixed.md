# Most known limits of 0.1.0-rc.5 fixed - 2 January 2027

- **Why**: the notes of `0.1.0-rc.5` name about twenty limits that can mislead someone or stop
  a common task, and the compatibility page names about forty smaller ones. The owner prefers a fix
  to a line that names a fault.
- **Workbench**: it connects again to the address it was started with, opens its second
  connection again, notices a silent network, filters closed groups of the object tree, keys a
  drafted `UPDATE` or `DELETE` by the primary key, and takes a path to import and a channel name.
- **Commands**: an early reader no longer changes the exit code of finished work. Read-only
  sessions refuse `VACUUM` and its kind. `audit`, `index-advisor`, `seed`, `snapshot`,
  `diagram`, `docs`, `ddl` and `analytics` leave less out.
- **Found by testing the four fixes of 1 January (546 to 549) together**: these hold. Older
  faults turned up and are fixed. The worst were an import that loaded columns by position
  against the names in its header, a snapshot check of a misspelled schema that could never
  fail, and a replaced draft that was dropped after the generated SQL had run. The printed
  cursor of `browse` could lead to the wrong page, and a pipe into plain mode ended with `0`
  after a lost connection.
- **Windows**: the Entra sign-in finds an Azure CLI from the ZIP package and from `pip`. The
  owner approved this on 1 January 2027. No real one was started on Windows.
- **For scripts**: the changelog marks each change of an exit code or an output in bold or by
  its number. The next release notes have to say them first.
- **Still open**: what the [compatibility page](../../support/compatibility.md#known-faults-of-010-rc5)
  still lists, such as `CHECK` constraints in `seed` and the keys of a 42 column window.
- **Verification**: recorded in the pull request.
