# Quickstart: Schema-aware completion

## TUI

1. Connect to the synthetic fixture with `ignatius connect <target>`.
2. Wait for the object tree/catalogue status to say it is loaded, or use the
   existing object reload action.
3. In the editor, type `SELECT * FROM ord`, press `Ctrl+K`, then press `Space`.
4. Use Up/Down to select `orders` in the `public` schema. Enter replaces `ord`
   with `"public"."orders"`. Esc closes the list and keeps the draft intact.
5. Press `Ctrl+Z` once after acceptance to restore the prefix and caret.
6. Open completion after `public.` to list objects in that schema. In
   `SELECT * FROM orders o WHERE o.`, completion offers columns from `orders`.

`Ctrl+Space` also works when the terminal forwards it. The command palette
offers **Show schema completion**.

Automatic popups are enabled by default. To keep typing quiet while retaining
explicit completion, add this to `config.toml`:

```toml
[ui]
completion = false
```

## Plain mode

Plain mode loads a schema snapshot on the first completion request.

```text
ignatius_demo => SELECT * FROM ord
... > \complete
2  orders  table, schema public
... > \use 2
Completion inserted: orders
... > ;
```

Enter the semicolon to run the completed statement. Use `\use <number>` or
a unique name. When multiple candidates match, use the number shown beside
the intended candidate in that session.

## Focused verification

```bash
cargo --locked test --lib completion
cargo --locked test --test editor_contract completion
cargo --locked test --test cli_contract plain_mode_
```

Start the disposable database when the integration test needs it:

```bash
cargo --locked xtask db up
cargo --locked xtask verify
```

The final verification report must separate focused test results, full-suite
results, live PostgreSQL evidence, and any skipped platform or terminal checks.
