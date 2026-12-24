//! Reads what a sync has to know about its tables on one server.

use crate::sync::TableKey;
use crate::sync::preflight::{ColumnShape, TableShape};
use tokio_postgres::GenericClient;

/// `$1` holds quoted names, so `pg_temp` works as it does in a statement.
/// `$2` says whether the tables will be truncated.
///
/// Triggers: a statement trigger of a partition does not fire for rows that
/// arrive through its parent, but TRUNCATE reaches every partition.
const TABLES: &str = r#"
    SELECT
        c.relkind::text AS relkind,
        COALESCE(pg_catalog.row_security_active(c.oid), false) AS row_security,
        EXISTS (
            SELECT 1 FROM pg_catalog.pg_partition_tree(c.oid) member
            JOIN pg_catalog.pg_class part ON part.oid = member.relid
            WHERE part.relkind = 'f'
        ) AS foreign_partition,
        ARRAY(
            SELECT DISTINCT tg.tgname::text
            FROM pg_catalog.pg_trigger tg
            WHERE NOT tg.tgisinternal
              AND (tg.tgrelid = c.oid
                   OR tg.tgrelid IN (SELECT relid FROM pg_catalog.pg_partition_tree(c.oid)))
              AND tg.tgenabled = ANY (
                  CASE pg_catalog.current_setting('session_replication_role')
                      WHEN 'replica' THEN '{A,R}' ELSE '{A,O}'
                  END::"char"[])
              AND ((tg.tgtype & 4 <> 0 AND (tg.tgrelid = c.oid OR tg.tgtype & 1 <> 0))
                   OR ($2 AND tg.tgtype & 32 <> 0))
            ORDER BY 1
        ) AS triggers,
        ARRAY(
            SELECT pg_catalog.format('%s.%s', ns.nspname, seq.relname)
            FROM pg_catalog.pg_depend d
            JOIN pg_catalog.pg_class seq ON seq.oid = d.objid AND seq.relkind = 'S'
            JOIN pg_catalog.pg_namespace ns ON ns.oid = seq.relnamespace
            WHERE d.classid = 'pg_catalog.pg_class'::pg_catalog.regclass
              AND d.refclassid = 'pg_catalog.pg_class'::pg_catalog.regclass
              AND d.refobjid = c.oid AND d.refobjsubid > 0 AND d.deptype IN ('a', 'i')
            ORDER BY 1
        ) AS sequences
    FROM pg_catalog.unnest($1::text[]) WITH ORDINALITY AS wanted(name, position)
    LEFT JOIN pg_catalog.pg_class c ON c.oid = pg_catalog.to_regclass(wanted.name)
    ORDER BY wanted.position"#;

/// A type is the same on two servers when its name, its modifier and its owner
/// agree. The owner is the extension it came with, which can be installed in
/// any schema, or else its schema. A domain also needs the same base type.
const COLUMNS: &str = r#"
    SELECT
        wanted.position::int8 AS position,
        a.attname::text AS name,
        pg_catalog.format_type(a.atttypid, a.atttypmod)::text AS data_type,
        ARRAY[
            COALESCE(
                (SELECT 'extension ' || e.extname::text
                 FROM pg_catalog.pg_depend d
                 JOIN pg_catalog.pg_extension e ON e.oid = d.refobjid
                 WHERE d.classid = 'pg_catalog.pg_type'::pg_catalog.regclass
                   AND d.objid = t.oid AND d.deptype = 'e'
                   AND d.refclassid = 'pg_catalog.pg_extension'::pg_catalog.regclass),
                'schema ' || ns.nspname::text),
            t.typname::text,
            a.atttypmod::text,
            CASE WHEN t.typtype = 'd'
                 THEN pg_catalog.format_type(t.typbasetype, t.typtypmod)::text END
        ] AS type_identity,
        CASE WHEN a.attgenerated <> ''
             THEN pg_catalog.pg_get_expr(ad.adbin, ad.adrelid) END AS generated,
        (base.typnamespace = 'pg_catalog'::pg_catalog.regnamespace
         AND base.typname ~ '^_?reg') AS holds_object_ids
    FROM pg_catalog.unnest($1::text[]) WITH ORDINALITY AS wanted(name, position)
    JOIN pg_catalog.pg_attribute a
      ON a.attrelid = pg_catalog.to_regclass(wanted.name) AND a.attnum > 0 AND NOT a.attisdropped
    JOIN pg_catalog.pg_type t ON t.oid = a.atttypid
    JOIN pg_catalog.pg_type base ON base.oid = COALESCE(NULLIF(t.typbasetype, 0), t.oid)
    JOIN pg_catalog.pg_namespace ns ON ns.oid = t.typnamespace
    LEFT JOIN pg_catalog.pg_attrdef ad ON ad.adrelid = a.attrelid AND ad.adnum = a.attnum
    ORDER BY wanted.position, a.attnum"#;

/// Describes `tables` on this server, in the order given.
pub(super) async fn read(
    client: &impl GenericClient,
    tables: &[TableKey],
    truncate: bool,
) -> Result<Vec<TableShape>, tokio_postgres::Error> {
    let names: Vec<String> = tables.iter().map(TableKey::qualified_sql).collect();
    let mut shapes: Vec<TableShape> = client
        .query(TABLES, &[&names, &truncate])
        .await?
        .iter()
        .zip(tables)
        .map(|(row, key)| TableShape {
            key: key.clone(),
            relkind: row.get("relkind"),
            row_security: row.get("row_security"),
            foreign_partition: row.get("foreign_partition"),
            triggers: row.get("triggers"),
            sequences: row.get("sequences"),
            columns: Vec::new(),
        })
        .collect();
    for row in client.query(COLUMNS, &[&names]).await? {
        let position: i64 = row.get("position");
        shapes[position as usize - 1].columns.push(ColumnShape {
            name: row.get("name"),
            data_type: row.get("data_type"),
            type_identity: row.get("type_identity"),
            generated: row.get("generated"),
            holds_object_ids: row.get("holds_object_ids"),
        });
    }
    Ok(shapes)
}
