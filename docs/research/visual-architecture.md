# Ignatius visual architecture

Four subtractive engineering diagrams grounded directly in the `ignatius-demolab` source tree (`0.1.0-rc.5` on `origin/main`). Each PNG is rendered at 2x scale from standalone HTML and inline SVG by [`scripts/render-demolab-visuals.py`](../../scripts/render-demolab-visuals.py).

## Execution safety pipeline

![Execution safety pipeline from key press to server confirmation](../assets/visuals/01_execution_safety_pipeline.png)

*Sources: `docs/architecture/runtime-state.md`, `docs/architecture/containers-and-components.md`, `src/query/classify.rs`, `src/exit_code.rs`, `docs/architecture/decisions/0005-statement-boundaries.md`.*

## TLS and credential boundary

![Transport encryption, credential routes, and single redaction boundary](../assets/visuals/02_tls_and_credential_boundary.png)

*Sources: `src/postgres/tls.rs`, `src/diagnostics/redaction.rs`, `Cargo.toml`, `docs/security/data-handling.md`, `docs/support/compatibility.md`, `docs/architecture/decisions/0004-tls-and-trust.md`, `0007-secret-handling.md`, `0011-credential-store.md`, `0012-enterprise-authentication-without-libpq.md`.*

Note on credentials: ADR-0011 explicitly rejects an OS credential store (`keyring`). Ignatius reads credentials from connection URIs or keyword strings, `PGPASSWORD`, permission-checked `.pgpass` files, masked TTY prompts, or cloud CLI token providers (`az`, `aws`, `gcloud`, or custom `[auth.providers]`) over required TLS.

## Built-in theme WCAG 2.1 contrast matrix

![WCAG 2.1 contrast span across all seven built-in themes and four surface tiers](../assets/visuals/03_theme_contrast_matrix.png)

*Sources: `src/ui/theme.rs` (24 semantic tokens parsed programmatically; 19 non-border foreground tokens evaluated across 4 surface tiers), `src/ui/theme/tests.rs`.*

Exact computed `min (token) / Text` contrast ratios across all four surface tiers (all 24 tokens verified present in every built-in theme):

| Theme | `Surface` | `SurfacePane` | `SurfaceAlt` | `SurfaceOverlay` |
| --- | --- | --- | --- | --- |
| `high-contrast` | 9.38:1 (Danger) / 21.00:1 | 9.38:1 (Danger) / 21.00:1 | 9.38:1 (Danger) / 21.00:1 | 8.50:1 (Danger) / 19.03:1 |
| `paper` | 5.82:1 (Focus) / 13.42:1 | 6.61:1 (Focus) / 15.23:1 | 5.46:1 (Focus) / 12.58:1 | 4.96:1 (Focus) / 11.43:1 |
| `light` | 4.92:1 (SyntaxComment) / 13.73:1 | 5.53:1 (SyntaxComment) / 15.42:1 | 4.79:1 (SyntaxComment) / 13.37:1 | 4.53:1 (SyntaxComment) / 12.62:1 |
| `atelier (default)` | 6.86:1 (Focus) / 15.89:1 | 6.44:1 (Focus) / 14.91:1 | 5.88:1 (Focus) / 13.62:1 | 5.23:1 (Focus) / 12.11:1 |
| `dark` | 6.68:1 (SyntaxComment) / 15.22:1 | 5.96:1 (SyntaxComment) / 13.58:1 | 5.39:1 (SyntaxComment) / 12.28:1 | 4.85:1 (SyntaxComment) / 11.04:1 |
| `field-industrial` | 6.18:1 (Focus) / 15.98:1 | 5.74:1 (Focus) / 14.84:1 | 5.20:1 (Focus) / 13.44:1 | 4.65:1 (Focus) / 12.03:1 |
| `material` | 6.70:1 (SyntaxComment) / 15.10:1 | 6.15:1 (SyntaxComment) / 13.87:1 | 5.47:1 (SyntaxComment) / 12.33:1 | 4.77:1 (SyntaxComment) / 10.76:1 |

## PostgreSQL 14 through 19 support window

![PostgreSQL 14 through 19 lifecycle mapped to Ignatius release windows](../assets/visuals/04_postgresql_support_window.png)

*Sources: `docs/support/compatibility.md` and `https://www.postgresql.org/support/versioning/` (verified 2027-01-02).*

| Major | Current minor | First release | Final release (EOL) | Ignatius window |
| --- | --- | --- | --- | --- |
| PostgreSQL 14 | `14.25` | 2021-09-30 | 2026-11-12 | v0.1.0 best-effort |
| PostgreSQL 15 | `15.20` | 2022-10-13 | 2027-11-11 | v0.1.0 and 0.2.0 |
| PostgreSQL 16 | `16.16` | 2023-09-14 | 2028-11-09 | v0.1.0 and 0.2.0 |
| PostgreSQL 17 | `17.12` | 2024-09-26 | 2029-11-08 | v0.1.0 and 0.2.0 |
| PostgreSQL 18 | `18.7` | 2025-09-25 | 2030-11-14 | v0.1.0 and 0.2.0 |
| PostgreSQL 19 | `19.0` | 2026-11-19 | 2031-11-19 | 0.2.0 planned |

## Reproducing these visuals

```bash
python3 scripts/render-demolab-visuals.py
```

The script requires Python 3 stdlib and Google Chrome at `/Applications/Google Chrome.app/Contents/MacOS/Google Chrome`. It regenerates all four HTML sources, renders 2x Retina PNGs into `docs/assets/visuals/`, verifies theme token completeness and plain ASCII hyphen hygiene, and updates `docs/research/visual-architecture.md` and self-contained `docs/research/visual-architecture.html`.
