# Connecting

Part of the [README](../../README.md). Connection URIs, flags, profiles, cloud identity and passwords.

## URIs and Flags

```bash
# A connection URI. Keep the password out of it.
ignatius connect "postgres://app_user@db.internal:5432/analytics?sslmode=verify-full"

# Multi-host failover with bounded statement, lock, and idle-in-transaction timeouts and search_path
ignatius connect --host primary.internal,standby.internal --port 5432 --username app_user --dbname analytics --target-session-attrs read-write --statement-timeout 30s --lock-timeout 500ms --idle-in-transaction-session-timeout 60s --search-path analytics,public

# Individual flags, asking PostgreSQL to enforce a read-only primary or standby session
ignatius connect --host db.internal --port 5432 --username app_user --dbname analytics --sslmode verify-full --read-only --target-session-attrs read-only

# A named profile
ignatius connect @production-orders
```

Multi-host lists (`host1,host2`, up to 16 endpoints) fail over sequentially alongside `target_session_attrs` (`any`, `read-write`, `read-only`, `primary`, `standby`), defaulting to `verify-full` whenever any candidate host is non-local, re-consulting `.pgpass` per endpoint, never downgrading TLS, and never retrying once a session succeeds. `--statement-timeout`, `--lock-timeout`, and `--idle-in-transaction-session-timeout` (or profile timeout settings up to 24h) enforce session timeouts at startup alongside `--search-path` (`SET search_path TO ...` using `quote_identifier`), while unsupported options such as `sslcrl` or `channel_binding` fail explicitly rather than being silently ignored.

`options` and `PGOPTIONS` work for the settings Ignatius has itself: the three timeouts, `search_path` and `default_transaction_read_only=on`.

```bash
PGOPTIONS="-c search_path=tenant_a -c statement_timeout=5s" ignatius query @staging -c "SELECT count(*) FROM orders"
```

Anything else in them is refused, and so are parameters such as `hostaddr`, `require_auth` and `ssl_min_protocol_version=TLSv1.3`, which would change the server or the protection of the connection. The message names the parameter, and the environment variable if it came from one. A parameter that only tunes the connection, such as `keepalives`, is not applied, and every command says so once on standard error. [The full list](../support/compatibility.md#server-options-and-refused-parameters).

When a server or the network goes silent, an idle connection ends after about three minutes, and the workbench then says "Connection lost". Ignatius asks with TCP keepalive after 60 seconds and then every 10, up to 12 times. This also keeps a firewall or load balancer from dropping an idle connection. While an answer is awaited for something that was sent, the operating system decides how long to try, often about 15 minutes.

In a URI, a password with special characters has to be encoded: `/` as `%2F`, `?` as `%3F`, `@` as `%40` and `%` as `%25`. A password file or the prompt takes it as it is.

## Configuration Profiles (`config.toml`)

Configuration lives in `~/.config/ignatius/config.toml` on Linux and macOS, or `%APPDATA%\ignatius\config.toml` on Windows. Profiles never store passwords.
When a full-screen session starts without a configuration file or a pending
crash recovery, the Studio Preference Tuner previews icons, theme, density,
mouse support, and motion. Review the destination and settings before saving.
Reopen it with `ignatius setup` or **Tune preferences** in the command palette
(`Ctrl+P` by default).

Press `Esc` during the first run to choose the built-in defaults and see
whether they were saved. On later visits, `Esc` cancels the preview.
Use `--no-setup` or `IGNATIUS_NO_SETUP=1` to bypass first-run setup without
creating a configuration file. Run `ignatius setup --install-font` to install
the bundled symbols font offline, then select `nerd-font` in the tuner to use
it. [First-run preferences and offline fonts](../support/compatibility.md#first-run-preferences-and-offline-fonts)

The full example, with every key explained, is under [Configuration Profiles](../../README.md#configuration-profiles-configtoml) in the README.

With profiles configured and no target argument passed, Ignatius opens a searchable connection picker; `Ctrl+K n` brings it back at any time. When you started with an address or flags instead, its first row, **Connect again as started**, uses the same ones again, for example after a lost connection. `nerd-font` icons are strictly opt-in and never guessed from terminal environment variables.

## Cloud Identity

Profiles can request short-lived tokens from your cloud CLI over TLS:

- `auth = "entra"` runs `az account get-access-token --resource-type oss-rdbms`
- `auth = "aws"` runs `aws rds generate-db-auth-token`
- `auth = "gcp"` runs `gcloud sql generate-login-token`

On Windows, the `bin` folder of the Google Cloud CLI must be on `PATH`, as Google's installer offers to do. For the Azure CLI it is the folder that holds `az.cmd` or `az.bat`:

| Azure CLI from | Folder on `PATH` |
| --- | --- |
| Microsoft's installer | `wbin`, which the installer adds |
| Microsoft's ZIP package | `bin` in the unpacked folder |
| `pip` | `Scripts` of that Python or virtual environment. After `pip install --user`, the folder of `python.exe` too |

Token negotiation is tested end-to-end against PostgreSQL over verified TLS; live cloud-hosted provider runs await controlled accounts as recorded in [the compatibility guide](../support/compatibility.md#cloud-identity-providers).

## Where Passwords Come From

Resolution order: connection string, `PGPASSWORD`, `.pgpass`, then a masked prompt. Any `.pgpass` readable by group or others is refused with the exact `chmod` fix. Secrets stay in memory only while authenticating, never land in config or history, and pass through a single redaction path before anything reaches display or logs.
