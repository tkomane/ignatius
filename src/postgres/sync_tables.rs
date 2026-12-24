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
/// agree, and what it is made of agrees in the same way. The owner is the extension
/// it came with, which can be installed in any schema, or else its schema.
///
/// `made_of` walks down from the type of each column: to the base type of a domain,
/// the element of an array, the subtype of a range, the range of a multirange and
/// the fields of a composite type in their order. Binary COPY sends the values of
/// those types and little else, so the same name over something else stores other
/// values. It stops at an extension, whose name stands for what it brings. The array
/// of such a type is followed to its element all the same: PostgreSQL 14 does not
/// count that array as a member of the extension, and 18 does.
///
/// Names are quoted as literals. Which identifiers need quotes depends on the
/// keywords of the server, so `%I` writes one name in two ways on two versions.
const COLUMNS: &str = r#"
    WITH RECURSIVE wanted_column AS (
        SELECT wanted.position, a.attrelid, a.attnum, a.attname, a.atttypid,
               a.atttypmod, a.attgenerated
        FROM pg_catalog.unnest($1::text[]) WITH ORDINALITY AS wanted(name, position)
        JOIN pg_catalog.pg_attribute a
          ON a.attrelid = pg_catalog.to_regclass(wanted.name)
         AND a.attnum > 0 AND NOT a.attisdropped
    ),
    described AS (
        SELECT t.oid,
               element.oid IS NOT NULL AS is_array,
               ext.extname IS NOT NULL AND element.oid IS NULL AS ends_here,
               t.typnamespace = 'pg_catalog'::pg_catalog.regnamespace
                   AND t.typname ~ '^_?reg' AS is_object_id,
               -- The name of an array says nothing that its element does not.
               -- int2vector and oidvector have elements too, but are no such array.
               CASE WHEN element.oid IS NOT NULL THEN 'array'
                    ELSE pg_catalog.format('%s %L.%L',
                        CASE WHEN ext.extname IS NULL THEN 'schema' ELSE 'extension' END,
                        COALESCE(ext.extname, ns.nspname), t.typname)
               END AS label
        FROM pg_catalog.pg_type t
        JOIN pg_catalog.pg_namespace ns ON ns.oid = t.typnamespace
        LEFT JOIN pg_catalog.pg_type element
          ON element.oid = t.typelem AND element.typarray = t.oid
        LEFT JOIN pg_catalog.pg_depend d
          ON d.classid = 'pg_catalog.pg_type'::pg_catalog.regclass
         AND d.objid = t.oid AND d.deptype = 'e'
         AND d.refclassid = 'pg_catalog.pg_extension'::pg_catalog.regclass
        LEFT JOIN pg_catalog.pg_extension ext ON ext.oid = d.refobjid
    ),
    made_of(position, attnum, place, part, type, typmod) AS (
        SELECT position, attnum, ARRAY[]::int4[], ''::text COLLATE "C", atttypid, atttypmod
        FROM wanted_column
        UNION ALL
        SELECT up.position, up.attnum, up.place || inner_type.place, inner_type.part COLLATE "C",
               inner_type.type, inner_type.typmod
        FROM made_of up
        JOIN described x ON x.oid = up.type AND NOT x.ends_here
        JOIN pg_catalog.pg_type t ON t.oid = up.type
        CROSS JOIN LATERAL (
            SELECT 0 AS place, 'domain over'::text AS part,
                   t.typbasetype AS type, t.typtypmod AS typmod
            WHERE t.typtype = 'd'
            UNION ALL
            SELECT 0, 'array of', t.typelem, up.typmod
            WHERE x.is_array
            UNION ALL
            SELECT 0, 'range over', r.rngsubtype, -1
            FROM pg_catalog.pg_range r WHERE r.rngtypid = t.oid
            UNION ALL
            SELECT 0, 'multirange over', r.rngtypid, -1
            FROM pg_catalog.pg_range r WHERE r.rngmultitypid = t.oid
            UNION ALL
            SELECT f.attnum::int4, pg_catalog.format('field %L', f.attname),
                   f.atttypid, f.atttypmod
            FROM pg_catalog.pg_attribute f
            WHERE t.typtype = 'c' AND f.attrelid = t.typrelid
              AND f.attnum > 0 AND NOT f.attisdropped
        ) inner_type
    ),
    parts AS (
        SELECT m.position, m.attnum,
               pg_catalog.array_agg(
                   pg_catalog.format('%s %s %s %s',
                       pg_catalog.cardinality(m.place), m.part, x.label, m.typmod)
                   ORDER BY m.place
               ) AS identity,
               pg_catalog.bool_or(x.is_object_id) AS holds_object_ids
        FROM made_of m
        JOIN described x ON x.oid = m.type
        GROUP BY m.position, m.attnum
    )
    SELECT
        a.position::int8 AS position,
        a.attname::text AS name,
        pg_catalog.format_type(a.atttypid, a.atttypmod)::text AS data_type,
        parts.identity AS type_identity,
        CASE WHEN a.attgenerated <> ''
             THEN pg_catalog.pg_get_expr(ad.adbin, ad.adrelid) END AS generated,
        parts.holds_object_ids AS holds_object_ids
    FROM wanted_column a
    JOIN parts ON parts.position = a.position AND parts.attnum = a.attnum
    LEFT JOIN pg_catalog.pg_attrdef ad ON ad.adrelid = a.attrelid AND ad.adnum = a.attnum
    ORDER BY a.position, a.attnum"#;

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
