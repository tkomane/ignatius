//! Reads the catalogue into the objects of a DDL script.
//!
//! PostgreSQL writes every definition that it can write itself. Columns, and
//! what surrounds them in `CREATE TABLE`, are assembled here. Whatever is found
//! and not written is named in [`DdlBundle::not_written`].

use std::collections::{BTreeMap, BTreeSet};

use tokio_postgres::Client;

use super::error::from_query_error;
use super::metadata::{ObjectKind, column_definitions, quote_identifier};
use crate::ddl::{
    DdlBundle, DdlCategory, DdlObject, DdlStage, canonical_drop_statement, format_enum_ddl,
    format_sequence_ddl,
};
use crate::diagnostics::Diagnostic;
use crate::query::identifiers::quote_literal;

/// Members of an extension come with `CREATE EXTENSION`, the sequence behind an
/// identity column with that column, and the constructors of a range type with
/// that type. One that is asked for by name is still written.
///
/// The catalogue is read as it was when the transaction began, and the functions
/// that write definitions look at the present. `pg_describe_object` does so too,
/// and answers NULL for what was dropped since. That is left out here, because
/// some of those functions fail on it.
const NOT_IMPLIED: &str = "($2::text IS NOT NULL OR NOT EXISTS ( \
     SELECT 1 FROM pg_catalog.pg_depend e \
     WHERE e.classid = 'CATALOG'::pg_catalog.regclass AND e.objid = x.oid \
       AND e.objsubid = 0 AND e.deptype IN (KINDS))) \
     AND pg_catalog.pg_describe_object('CATALOG'::pg_catalog.regclass, x.oid, 0) IS NOT NULL";

/// The queries that list objects, one per kind. `$1` is the schema and `$2` the
/// name of one object, or NULL for all.
const TYPES: &str = "SELECT x.oid, x.typname::text AS name, x.typtype::text AS kind, \
        ARRAY(SELECT e.enumlabel::text FROM pg_catalog.pg_enum e \
              WHERE e.enumtypid = x.oid ORDER BY e.enumsortorder) AS labels, \
        ARRAY(SELECT pg_catalog.format('%I %s%s', a.attname, \
                  pg_catalog.format_type(a.atttypid, a.atttypmod), \
                  CASE WHEN a.attcollation NOT IN (0, t.typcollation) \
                       THEN ' COLLATE ' || a.attcollation::pg_catalog.regcollation::text \
                       ELSE '' END) \
              FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_type t ON t.oid = a.atttypid \
              WHERE a.attrelid = x.typrelid AND a.attnum > 0 AND NOT a.attisdropped \
              ORDER BY a.attnum) AS attributes, \
        pg_catalog.concat(pg_catalog.format_type(x.typbasetype, x.typtypmod), \
            CASE WHEN x.typcollation NOT IN (0, b.typcollation) \
                 THEN ' COLLATE ' || x.typcollation::pg_catalog.regcollation::text END, \
            ' DEFAULT ' || pg_catalog.pg_get_expr(x.typdefaultbin, 0), \
            CASE WHEN x.typnotnull THEN ' NOT NULL' END, \
            (SELECT pg_catalog.string_agg(pg_catalog.format(' CONSTRAINT %I %s', c.conname, \
                        pg_catalog.pg_get_constraintdef(c.oid)), '' ORDER BY c.conname) \
             FROM pg_catalog.pg_constraint c \
             WHERE c.contypid = x.oid AND c.contype = 'c')) AS domain \
     FROM pg_catalog.pg_type x \
     JOIN pg_catalog.pg_namespace n ON n.oid = x.typnamespace \
     LEFT JOIN pg_catalog.pg_type b ON b.oid = x.typbasetype \
     LEFT JOIN pg_catalog.pg_class r ON r.oid = x.typrelid \
     WHERE n.nspname = $1 AND ($2::text IS NULL OR x.typname::text = $2) \
       AND (x.typtype IN ('e', 'd') OR r.relkind = 'c')";

const SEQUENCES: &str = "SELECT x.oid, x.relname::text AS name, \
        pg_catalog.format_type(s.seqtypid, NULL)::text AS data_type, \
        s.seqstart, s.seqincrement, s.seqmin, s.seqmax, s.seqcache, s.seqcycle \
     FROM pg_catalog.pg_sequence s \
     JOIN pg_catalog.pg_class x ON x.oid = s.seqrelid \
     JOIN pg_catalog.pg_namespace n ON n.oid = x.relnamespace \
     WHERE n.nspname = $1 AND ($2::text IS NULL OR x.relname::text = $2)";

const RELATIONS: &str = "SELECT x.oid, x.relname::text AS name, x.relkind::text AS kind, \
        x.relpersistence = 'u' AS unlogged, x.relispartition AS is_partition, \
        COALESCE(x.reloptions, '{}') AS options, \
        pg_catalog.pg_get_partkeydef(x.oid) AS partition_key, \
        pg_catalog.pg_get_expr(x.relpartbound, x.oid) AS bound, \
        ARRAY(SELECT h.inhparent::pg_catalog.regclass::text FROM pg_catalog.pg_inherits h \
              WHERE h.inhrelid = x.oid AND x.relkind IN ('r', 'p', 'f') \
              ORDER BY h.inhseqno) AS parents, \
        (SELECT pg_catalog.format('SERVER %I%s', s.srvname, \
                    ' OPTIONS (' || (SELECT pg_catalog.string_agg( \
                        pg_catalog.format('%I %L', o.option_name, o.option_value), ', ') \
                     FROM pg_catalog.pg_options_to_table(f.ftoptions) o) || ')') \
         FROM pg_catalog.pg_foreign_table f \
         JOIN pg_catalog.pg_foreign_server s ON s.oid = f.ftserver \
         WHERE f.ftrelid = x.oid) AS server, \
        CASE WHEN x.relkind IN ('v', 'm') THEN pg_catalog.pg_get_viewdef(x.oid, true) \
             WHEN x.relkind = 'i' THEN pg_catalog.pg_get_indexdef(x.oid) \
             WHEN x.relkind = 'I' THEN pg_catalog.regexp_replace( \
                 pg_catalog.pg_get_indexdef(x.oid), ' ON ONLY ', ' ON ') \
             END AS definition \
     FROM pg_catalog.pg_class x \
     JOIN pg_catalog.pg_namespace n ON n.oid = x.relnamespace \
     WHERE n.nspname = $1 AND ($2::text IS NULL OR x.relname::text = $2) \
       AND (x.relkind IN ('r', 'p', 'f', 'v', 'm') \
            OR $2::text IS NOT NULL AND x.relkind IN ('i', 'I'))";

const ROUTINES: &str = "SELECT x.oid, x.proname::text AS name, \
        pg_catalog.pg_get_functiondef(x.oid)::text AS definition, \
        pg_catalog.pg_get_function_identity_arguments(x.oid)::text AS arguments, \
        x.prokind = 'p' AS is_procedure \
     FROM pg_catalog.pg_proc x \
     JOIN pg_catalog.pg_namespace n ON n.oid = x.pronamespace \
     WHERE n.nspname = $1 AND x.prokind IN ('f', 'p', 'w') \
       AND ($2::text IS NULL OR x.proname::text = $2)";

/// Keys and checks, which belong to `CREATE TABLE`. A constraint that only comes
/// from a parent comes with that parent, and a NOT NULL one with its column.
const CONSTRAINTS: &str = "SELECT t.conrelid, t.conname::text AS name, \
        pg_catalog.pg_get_constraintdef(t.oid)::text AS definition \
     FROM pg_catalog.pg_constraint t \
     WHERE t.conrelid = ANY ($1::oid[]) AND t.contype IN ('p', 'u', 'c', 'x') \
       AND t.conparentid = 0 AND t.conislocal \
       AND pg_catalog.pg_describe_object('pg_catalog.pg_constraint'::pg_catalog.regclass, \
                                         t.oid, 0) IS NOT NULL \
     ORDER BY t.contype <> 'p', t.conname";

/// What has to wait until every object exists: the owner, the stage and the
/// statement. `$1` holds the relations and sequences. A part that was dropped
/// since the transaction began is left out, as in [`NOT_IMPLIED`].
///
/// An index on a partitioned table also makes those of the partitions. It is not valid when
/// it was made with `ON ONLY` and some partition has none attached. Such an index keeps
/// `ON ONLY`, and the ones that are attached to it get statements of their own.
const LATE: &str = "SELECT s.owner, s.stage, s.statement FROM ( \
     SELECT i.indrelid AS owner, 'index' AS stage, 0 AS place, x.relname::text AS name, \
            CASE WHEN x.relkind = 'I' AND i.indisvalid THEN pg_catalog.regexp_replace( \
                     pg_catalog.pg_get_indexdef(x.oid), ' ON ONLY ', ' ON ') \
                 ELSE pg_catalog.pg_get_indexdef(x.oid) END AS statement \
     FROM pg_catalog.pg_index i JOIN pg_catalog.pg_class x ON x.oid = i.indexrelid \
     WHERE i.indrelid = ANY ($1::oid[]) \
       AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_constraint c \
                       WHERE c.conindid = x.oid AND c.contype <> 'f') \
       AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_inherits h \
                       JOIN pg_catalog.pg_index whole ON whole.indexrelid = h.inhparent \
                       WHERE h.inhrelid = x.oid \
                         AND (whole.indisvalid OR whole.indrelid <> ALL ($1::oid[]))) \
     UNION ALL \
     SELECT i.indrelid, 'index', 1, x.relname::text, \
            pg_catalog.format('ALTER INDEX %s ATTACH PARTITION %s', \
                h.inhparent::pg_catalog.regclass, x.oid::pg_catalog.regclass) \
     FROM pg_catalog.pg_index i JOIN pg_catalog.pg_class x ON x.oid = i.indexrelid \
     JOIN pg_catalog.pg_inherits h ON h.inhrelid = x.oid \
     JOIN pg_catalog.pg_index whole ON whole.indexrelid = h.inhparent \
     WHERE i.indrelid = ANY ($1::oid[]) AND whole.indrelid = ANY ($1::oid[]) \
       AND NOT whole.indisvalid \
       AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_constraint c \
                       WHERE c.conindid = x.oid AND c.contype <> 'f') \
     UNION ALL \
     SELECT x.stxrelid, 'statistics', 0, x.stxname::text, \
            pg_catalog.pg_get_statisticsobjdef(x.oid) \
     FROM pg_catalog.pg_statistic_ext x WHERE x.stxrelid = ANY ($1::oid[]) \
     UNION ALL \
     SELECT d.objid, 'ownership', 0, '', pg_catalog.format('ALTER SEQUENCE %s OWNED BY %s.%I', \
                d.objid::pg_catalog.regclass, d.refobjid::pg_catalog.regclass, a.attname) \
     FROM pg_catalog.pg_depend d \
     JOIN pg_catalog.pg_sequence q ON q.seqrelid = d.objid \
     JOIN pg_catalog.pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
     WHERE d.classid = 'pg_catalog.pg_class'::pg_catalog.regclass \
       AND d.refclassid = 'pg_catalog.pg_class'::pg_catalog.regclass \
       AND d.deptype = 'a' AND d.objid = ANY ($1::oid[]) \
     UNION ALL \
     SELECT t.conrelid, 'foreign key', 0, t.conname::text, \
            pg_catalog.format('ALTER TABLE %s ADD CONSTRAINT %I %s', \
                t.conrelid::pg_catalog.regclass, t.conname, pg_catalog.pg_get_constraintdef(t.oid)) \
     FROM pg_catalog.pg_constraint t \
     WHERE t.contype = 'f' AND t.conparentid = 0 AND t.conrelid = ANY ($1::oid[]) \
       AND pg_catalog.pg_describe_object('pg_catalog.pg_constraint'::pg_catalog.regclass, \
                                         t.oid, 0) IS NOT NULL \
     UNION ALL \
     SELECT r.ev_class, 'rule', 0, r.rulename::text, pg_catalog.pg_get_ruledef(r.oid) \
     FROM pg_catalog.pg_rewrite r \
     WHERE r.rulename <> '_RETURN' AND r.ev_class = ANY ($1::oid[]) \
       AND pg_catalog.pg_describe_object('pg_catalog.pg_rewrite'::pg_catalog.regclass, \
                                         r.oid, 0) IS NOT NULL \
     UNION ALL \
     SELECT r.ev_class, 'rule', 1, r.rulename::text, \
            pg_catalog.format('ALTER TABLE %s %s RULE %I', r.ev_class::pg_catalog.regclass, \
                CASE r.ev_enabled WHEN 'D' THEN 'DISABLE' WHEN 'R' THEN 'ENABLE REPLICA' \
                                  ELSE 'ENABLE ALWAYS' END, r.rulename) \
     FROM pg_catalog.pg_rewrite r \
     WHERE r.rulename <> '_RETURN' AND r.ev_enabled <> 'O' AND r.ev_class = ANY ($1::oid[]) \
       AND pg_catalog.pg_describe_object('pg_catalog.pg_rewrite'::pg_catalog.regclass, \
                                         r.oid, 0) IS NOT NULL \
     UNION ALL \
     SELECT g.tgrelid, 'trigger', 0, g.tgname::text, pg_catalog.pg_get_triggerdef(g.oid) \
     FROM pg_catalog.pg_trigger g \
     WHERE NOT g.tgisinternal AND g.tgparentid = 0 AND g.tgrelid = ANY ($1::oid[]) \
     UNION ALL \
     SELECT g.tgrelid, 'trigger', 1, g.tgname::text, \
            pg_catalog.format('ALTER TABLE %s %s TRIGGER %I', g.tgrelid::pg_catalog.regclass, \
                CASE g.tgenabled WHEN 'D' THEN 'DISABLE' WHEN 'R' THEN 'ENABLE REPLICA' \
                                 ELSE 'ENABLE ALWAYS' END, g.tgname) \
     FROM pg_catalog.pg_trigger g \
     WHERE NOT g.tgisinternal AND g.tgparentid = 0 AND g.tgenabled <> 'O' \
       AND g.tgrelid = ANY ($1::oid[]) \
       AND pg_catalog.pg_describe_object('pg_catalog.pg_trigger'::pg_catalog.regclass, \
                                         g.oid, 0) IS NOT NULL \
     UNION ALL \
     SELECT c.oid, 'row security', 0, v.action, \
            pg_catalog.format('ALTER TABLE %s %s ROW LEVEL SECURITY', \
                c.oid::pg_catalog.regclass, v.action) \
     FROM pg_catalog.pg_class c \
     CROSS JOIN LATERAL (VALUES ('ENABLE', c.relrowsecurity), \
                                ('FORCE', c.relforcerowsecurity)) AS v(action, is_on) \
     WHERE v.is_on AND c.oid = ANY ($1::oid[]) \
     UNION ALL \
     SELECT p.polrelid, 'row security', 1, p.polname::text, \
            pg_catalog.concat(pg_catalog.format('CREATE POLICY %I ON %s AS %s FOR %s TO %s', \
                p.polname, p.polrelid::pg_catalog.regclass, \
                CASE WHEN p.polpermissive THEN 'PERMISSIVE' ELSE 'RESTRICTIVE' END, \
                CASE p.polcmd WHEN 'r' THEN 'SELECT' WHEN 'a' THEN 'INSERT' WHEN 'w' THEN 'UPDATE' \
                              WHEN 'd' THEN 'DELETE' ELSE 'ALL' END, \
                (SELECT pg_catalog.string_agg(CASE WHEN o.role = 0 THEN 'PUBLIC' \
                            ELSE pg_catalog.quote_ident(pg_catalog.pg_get_userbyid(o.role)) END, ', ') \
                 FROM pg_catalog.unnest(p.polroles) AS o(role))), \
                ' USING (' || pg_catalog.pg_get_expr(p.polqual, p.polrelid) || ')', \
                ' WITH CHECK (' || pg_catalog.pg_get_expr(p.polwithcheck, p.polrelid) || ')') \
     FROM pg_catalog.pg_policy p \
     WHERE p.polrelid = ANY ($1::oid[]) \
       AND pg_catalog.pg_describe_object('pg_catalog.pg_policy'::pg_catalog.regclass, \
                                         p.oid, 0) IS NOT NULL) s \
     ORDER BY s.stage, s.place, s.name";

/// Every catalogue row that belongs to one of the objects in `$1` and `$2`
/// (catalogue and OID), with the object it belongs to. `is_part` tells a part of
/// `CREATE` from a statement that comes later.
const PARTS: &str = "WITH wanted AS ( \
         SELECT o.class, o.oid FROM ROWS FROM (pg_catalog.unnest($1::oid[]), \
             pg_catalog.unnest($2::oid[])) AS o(class, oid)), \
     parts AS ( \
         SELECT w.class AS owner_class, w.oid AS owner, w.class, w.oid, true AS is_part FROM wanted w \
         UNION ALL SELECT w.class, w.oid, 'pg_catalog.pg_class'::pg_catalog.regclass, t.typrelid, true \
             FROM wanted w JOIN pg_catalog.pg_type t ON t.oid = w.oid \
             WHERE w.class = 'pg_catalog.pg_type'::pg_catalog.regclass AND t.typrelid <> 0 \
         UNION ALL SELECT w.class, w.oid, 'pg_catalog.pg_attrdef'::pg_catalog.regclass, d.oid, true \
             FROM wanted w JOIN pg_catalog.pg_attrdef d ON d.adrelid = w.oid \
             WHERE w.class = 'pg_catalog.pg_class'::pg_catalog.regclass \
         UNION ALL SELECT w.class, w.oid, 'pg_catalog.pg_rewrite'::pg_catalog.regclass, r.oid, \
                          r.rulename = '_RETURN' \
             FROM wanted w JOIN pg_catalog.pg_rewrite r ON r.ev_class = w.oid \
             WHERE w.class = 'pg_catalog.pg_class'::pg_catalog.regclass \
         UNION ALL SELECT w.class, w.oid, 'pg_catalog.pg_constraint'::pg_catalog.regclass, c.oid, \
                          c.contype NOT IN ('f', 't') \
             FROM wanted w JOIN pg_catalog.pg_constraint c \
               ON c.conparentid = 0 \
              AND (c.conrelid = w.oid AND w.class = 'pg_catalog.pg_class'::pg_catalog.regclass \
                   OR c.contypid = w.oid AND w.class = 'pg_catalog.pg_type'::pg_catalog.regclass) \
         UNION ALL SELECT w.class, w.oid, 'pg_catalog.pg_class'::pg_catalog.regclass, i.indexrelid, false \
             FROM wanted w JOIN pg_catalog.pg_index i ON i.indrelid = w.oid \
             WHERE w.class = 'pg_catalog.pg_class'::pg_catalog.regclass \
         UNION ALL SELECT w.class, w.oid, 'pg_catalog.pg_trigger'::pg_catalog.regclass, g.oid, false \
             FROM wanted w JOIN pg_catalog.pg_trigger g ON g.tgrelid = w.oid AND NOT g.tgisinternal AND g.tgparentid = 0 \
             WHERE w.class = 'pg_catalog.pg_class'::pg_catalog.regclass \
         UNION ALL SELECT w.class, w.oid, 'pg_catalog.pg_policy'::pg_catalog.regclass, p.oid, false \
             FROM wanted w JOIN pg_catalog.pg_policy p ON p.polrelid = w.oid \
             WHERE w.class = 'pg_catalog.pg_class'::pg_catalog.regclass \
         UNION ALL SELECT w.class, w.oid, 'pg_catalog.pg_statistic_ext'::pg_catalog.regclass, s.oid, false \
             FROM wanted w JOIN pg_catalog.pg_statistic_ext s ON s.stxrelid = w.oid \
             WHERE w.class = 'pg_catalog.pg_class'::pg_catalog.regclass) ";

/// What each object refers to. A row type stands for its table, an array for
/// its element, and a member of an extension for that extension. A sequence
/// refers to the column that owns it, which comes later.
const NEEDS: &str = "SELECT DISTINCT p.owner_class, p.owner, \
        p.is_part AND own.relkind IS DISTINCT FROM 'S' AS is_part, \
        t.class AS needed_class, t.oid AS needed, \
        pg_catalog.pg_describe_object(t.class, t.oid, 0) AS label \
     FROM parts p \
     LEFT JOIN pg_catalog.pg_class own \
       ON own.oid = p.owner AND p.owner_class = 'pg_catalog.pg_class'::pg_catalog.regclass \
     JOIN pg_catalog.pg_depend d ON d.classid = p.class AND d.objid = p.oid \
      AND d.deptype IN ('n', 'a') AND d.refobjid >= 16384 \
      AND d.refclassid <> 'pg_catalog.pg_namespace'::pg_catalog.regclass \
     LEFT JOIN pg_catalog.pg_type y \
       ON y.oid = d.refobjid AND d.refclassid = 'pg_catalog.pg_type'::pg_catalog.regclass \
     LEFT JOIN pg_catalog.pg_type z \
       ON z.oid = CASE WHEN y.typcategory = 'A' AND y.typelem <> 0 THEN y.typelem ELSE y.oid END \
     LEFT JOIN pg_catalog.pg_class r ON r.oid = z.typrelid AND r.relkind <> 'c' \
     CROSS JOIN LATERAL (SELECT \
         CASE WHEN r.oid IS NOT NULL THEN 'pg_catalog.pg_class'::pg_catalog.regclass::oid \
              ELSE d.refclassid END AS class, COALESCE(r.oid, z.oid, d.refobjid) AS oid) o \
     LEFT JOIN pg_catalog.pg_depend e \
       ON e.classid = o.class AND e.objid = o.oid AND e.deptype = 'e' \
     CROSS JOIN LATERAL (SELECT COALESCE(e.refclassid, o.class) AS class, \
                                COALESCE(e.refobjid, o.oid) AS oid) t \
     WHERE (t.class, t.oid) <> (p.owner_class, p.owner) \
       AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_index i WHERE i.indexrelid = t.oid \
                         AND t.class = 'pg_catalog.pg_class'::pg_catalog.regclass) \
       AND NOT EXISTS (SELECT 1 FROM parts q WHERE q.class = t.class AND q.oid = t.oid \
                         AND q.owner_class = p.owner_class AND q.owner = p.owner)";

const COMMENTS: &str = "SELECT p.owner_class, p.owner, i.type AS kind, i.identity, \
        pg_catalog.quote_ident(c.conname) || ' ON DOMAIN ' || c.contypid::pg_catalog.regtype::text \
            AS on_domain, \
        d.description \
     FROM parts p \
     JOIN pg_catalog.pg_description d ON d.classoid = p.class AND d.objoid = p.oid \
     LEFT JOIN pg_catalog.pg_constraint c \
       ON c.oid = p.oid AND p.class = 'pg_catalog.pg_constraint'::pg_catalog.regclass \
     CROSS JOIN LATERAL pg_catalog.pg_identify_object(d.classoid, d.objoid, d.objsubid) i \
     WHERE p.class <> 'pg_catalog.pg_extension'::pg_catalog.regclass \
     ORDER BY d.objsubid, i.type, i.identity";

/// What was found and no statement is written for.
const NOT_WRITTEN: &str = "SELECT n.note FROM ( \
     SELECT pg_catalog.pg_describe_object(o.class, o.oid, 0) AS note, o.class, o.oid, \
            o.schema, o.name \
     FROM (SELECT 'pg_catalog.pg_type'::pg_catalog.regclass AS class, t.oid, \
                  t.typnamespace AS schema, t.typname AS name \
           FROM pg_catalog.pg_type t \
           WHERE t.typtype IN ('r', 'b') AND NOT EXISTS ( \
               SELECT 1 FROM pg_catalog.pg_type a WHERE a.typarray = t.oid) \
           UNION ALL SELECT 'pg_catalog.pg_proc'::pg_catalog.regclass, oid, pronamespace, proname \
               FROM pg_catalog.pg_proc WHERE prokind = 'a' \
           UNION ALL SELECT 'pg_catalog.pg_operator'::pg_catalog.regclass, oid, oprnamespace, oprname \
               FROM pg_catalog.pg_operator \
           UNION ALL SELECT 'pg_catalog.pg_opclass'::pg_catalog.regclass, oid, opcnamespace, opcname \
               FROM pg_catalog.pg_opclass \
           UNION ALL SELECT 'pg_catalog.pg_opfamily'::pg_catalog.regclass, oid, opfnamespace, opfname \
               FROM pg_catalog.pg_opfamily \
           UNION ALL SELECT 'pg_catalog.pg_collation'::pg_catalog.regclass, oid, collnamespace, collname \
               FROM pg_catalog.pg_collation \
           UNION ALL SELECT 'pg_catalog.pg_conversion'::pg_catalog.regclass, oid, connamespace, conname \
               FROM pg_catalog.pg_conversion \
           UNION ALL SELECT 'pg_catalog.pg_ts_config'::pg_catalog.regclass, oid, cfgnamespace, cfgname \
               FROM pg_catalog.pg_ts_config \
           UNION ALL SELECT 'pg_catalog.pg_ts_dict'::pg_catalog.regclass, oid, dictnamespace, dictname \
               FROM pg_catalog.pg_ts_dict \
           UNION ALL SELECT 'pg_catalog.pg_ts_parser'::pg_catalog.regclass, oid, prsnamespace, prsname \
               FROM pg_catalog.pg_ts_parser \
           UNION ALL SELECT 'pg_catalog.pg_ts_template'::pg_catalog.regclass, oid, tmplnamespace, tmplname \
               FROM pg_catalog.pg_ts_template) o \
     UNION ALL \
     SELECT v.what || ' of ' || pg_catalog.pg_describe_object( \
                'pg_catalog.pg_class'::pg_catalog.regclass, c.oid, 0), \
            'pg_catalog.pg_class'::pg_catalog.regclass, c.oid, c.relnamespace, c.relname \
     FROM pg_catalog.pg_class c \
     LEFT JOIN pg_catalog.pg_am m ON m.oid = c.relam AND c.relkind IN ('r', 'p', 'm') \
     CROSS JOIN LATERAL (VALUES \
         ('tablespace', c.reltablespace <> 0), \
         ('table access method ' || m.amname, m.amname <> 'heap'), \
         ('OF type', c.reloftype <> 0), \
         ('replica identity', c.relreplident NOT IN ('d', 'n') OR \
             c.relreplident = 'n' AND c.relkind IN ('r', 'p')), \
         ('the index that CLUSTER uses', EXISTS (SELECT 1 FROM pg_catalog.pg_index i \
             WHERE i.indrelid = c.oid AND i.indisclustered)), \
         ('names of NOT NULL constraints', EXISTS ( \
             SELECT 1 FROM pg_catalog.pg_constraint t JOIN pg_catalog.pg_attribute a \
               ON a.attrelid = t.conrelid AND a.attnum = t.conkey[1] \
             WHERE t.conrelid = c.oid AND t.contype = 'n' AND t.conislocal \
               AND t.conname <> pg_catalog.concat(c.relname, '_', a.attname, '_not_null'))), \
         ('TOAST storage options', EXISTS (SELECT 1 FROM pg_catalog.pg_class t \
             WHERE t.oid = c.reltoastrelid AND t.reloptions IS NOT NULL)), \
         ('column storage, compression, statistics or foreign options', EXISTS ( \
             SELECT 1 FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_type t ON t.oid = a.atttypid \
             WHERE a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
               AND (a.attstorage <> t.typstorage OR a.attcompression <> '' \
                    OR a.attstattarget >= 0 OR a.attoptions::text ~ 'n_distinct' \
                    OR a.attfdwoptions IS NOT NULL))), \
         ('NOT NULL constraints that are not validated or not inherited', EXISTS ( \
             SELECT 1 FROM pg_catalog.pg_constraint t \
             WHERE t.conrelid = c.oid AND t.contype = 'n' \
               AND (NOT t.convalidated OR t.connoinherit))), \
         ('defaults or NOT NULL that differ from the parent table', EXISTS ( \
             SELECT 1 FROM pg_catalog.pg_inherits h \
             JOIN pg_catalog.pg_attribute p ON p.attrelid = h.inhparent AND p.attnum > 0 \
             JOIN pg_catalog.pg_attribute a \
               ON a.attrelid = c.oid AND a.attname = p.attname AND NOT a.attislocal \
             LEFT JOIN pg_catalog.pg_attrdef pd ON pd.adrelid = p.attrelid AND pd.adnum = p.attnum \
             LEFT JOIN pg_catalog.pg_attrdef ad ON ad.adrelid = a.attrelid AND ad.adnum = a.attnum \
             WHERE h.inhrelid = c.oid \
               AND (p.attnotnull <> a.attnotnull \
                    OR pg_catalog.pg_get_expr(pd.adbin, pd.adrelid) \
                       IS DISTINCT FROM pg_catalog.pg_get_expr(ad.adbin, ad.adrelid)))) \
     ) AS v(what, is_found) \
     WHERE v.is_found AND c.relkind IN ('r', 'p', 'f', 'm')) n \
     JOIN pg_catalog.pg_namespace s ON s.oid = n.schema \
     WHERE s.nspname = $1 AND ($2::text IS NULL OR n.name::text = $2) \
       AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend e \
                       WHERE e.classid = n.class AND e.objid = n.oid AND e.objsubid = 0 \
                         AND e.deptype IN ('e', 'i')) \
     ORDER BY n.note";

/// The objects of a schema, or those called `object`, with what they need.
///
/// Definitions follow the `search_path` of the session: an object that it
/// reaches is named without its schema.
pub(super) async fn collect(
    client: &Client,
    schema: &str,
    object: Option<&str>,
) -> Result<DdlBundle, Diagnostic> {
    let list = async |sql: &str, catalogue: &str, implied: &str| {
        let members = NOT_IMPLIED
            .replace("CATALOG", catalogue)
            .replace("KINDS", implied);
        client
            .query(
                &format!("{sql} AND {members} ORDER BY name, oid"),
                &[&schema, &object],
            )
            .await
            .map_err(|err| from_query_error(&err, 0))
    };
    let failed = |err: tokio_postgres::Error| from_query_error(&err, 0);
    let mut objects = Vec::new();

    // The catalogues whose OIDs name the objects of a script.
    let ids = client
        .query_one(
            "SELECT 'pg_catalog.pg_type'::pg_catalog.regclass::oid, \
                    'pg_catalog.pg_class'::pg_catalog.regclass::oid, \
                    'pg_catalog.pg_proc'::pg_catalog.regclass::oid, \
                    'pg_catalog.pg_extension'::pg_catalog.regclass::oid",
            &[],
        )
        .await
        .map_err(failed)?;
    let (types, relations, routines, extensions): (u32, u32, u32, u32) =
        (ids.get(0), ids.get(1), ids.get(2), ids.get(3));
    let entry = |category, kind, class: u32, row: &tokio_postgres::Row, create_statement| {
        let name: String = row.get("name");
        DdlObject {
            category,
            kind,
            schema: schema.to_owned(),
            drop_statement: canonical_drop_statement(kind, schema, &name, None),
            name,
            create_statement,
            dependent_statements: Vec::new(),
            late_statements: Vec::new(),
            id: (class, row.get("oid")),
            needs: BTreeSet::new(),
        }
    };

    if object.is_none() {
        let rows = client
            .query(
                "SELECT x.oid, x.extname::text AS name FROM pg_catalog.pg_extension x \
                 JOIN pg_catalog.pg_namespace n ON n.oid = x.extnamespace \
                 WHERE n.nspname = $1 ORDER BY x.extname",
                &[&schema],
            )
            .await
            .map_err(failed)?;
        for row in &rows {
            let create = format!(
                "CREATE EXTENSION IF NOT EXISTS {} WITH SCHEMA {};",
                quote_identifier(row.get("name")),
                quote_identifier(schema)
            );
            let mut extension = entry(
                DdlCategory::Extension,
                ObjectKind::Extension,
                extensions,
                row,
                create,
            );
            // Dropping one takes its objects out of every schema.
            extension.drop_statement.clear();
            objects.push(extension);
        }
    }

    for row in &list(TYPES, "pg_catalog.pg_type", "'e'").await? {
        let name: String = row.get("name");
        let qualified = format!("{}.{}", quote_identifier(schema), quote_identifier(&name));
        let (word, create) = match row.get::<_, String>("kind").as_str() {
            "e" => (
                "TYPE",
                format_enum_ddl(schema, &name, &row.get::<_, Vec<String>>("labels")),
            ),
            "d" => (
                "DOMAIN",
                format!(
                    "CREATE DOMAIN {qualified} AS {};",
                    row.get::<_, &str>("domain")
                ),
            ),
            _ => (
                "TYPE",
                format!(
                    "CREATE TYPE {qualified} AS ({});",
                    row.get::<_, Vec<String>>("attributes").join(", ")
                ),
            ),
        };
        let mut entry = entry(DdlCategory::Type, ObjectKind::Table, types, row, create);
        entry.drop_statement = format!("DROP {word} IF EXISTS {qualified} CASCADE;");
        objects.push(entry);
    }

    for row in &list(SEQUENCES, "pg_catalog.pg_class", "'e', 'i'").await? {
        let create = format_sequence_ddl(crate::ddl::SequenceDdlSpec {
            schema,
            name: row.get("name"),
            data_type: row.get("data_type"),
            start_value: row.get("seqstart"),
            increment_by: row.get("seqincrement"),
            min_value: row.get("seqmin"),
            max_value: row.get("seqmax"),
            cache_size: row.get("seqcache"),
            is_cycled: row.get("seqcycle"),
        });
        objects.push(entry(
            DdlCategory::Sequence,
            ObjectKind::Sequence,
            relations,
            row,
            create,
        ));
    }

    let relation_rows = list(RELATIONS, "pg_catalog.pg_class", "'e'").await?;
    let mut columns = column_definitions(client, schema, object).await?;
    let mut constraints = BTreeMap::<u32, Vec<String>>::new();
    let relation_ids: Vec<u32> = relation_rows.iter().map(|row| row.get("oid")).collect();
    for row in &client
        .query(CONSTRAINTS, &[&relation_ids])
        .await
        .map_err(failed)?
    {
        let Some(definition) = row.get::<_, Option<&str>>("definition") else {
            continue;
        };
        constraints
            .entry(row.get("conrelid"))
            .or_default()
            .push(format!(
                "ADD CONSTRAINT {} {definition};",
                quote_identifier(row.get("name")),
            ));
    }
    for row in &relation_rows {
        let name: String = row.get("name");
        let relkind: String = row.get("kind");
        let Some(kind) = ObjectKind::from_relkind(&relkind.replace('I', "i")) else {
            continue;
        };
        let qualified = format!("{}.{}", quote_identifier(schema), quote_identifier(&name));
        let options = storage_options(&row.get::<_, Vec<String>>("options"));
        let definition: Option<String> = row.get("definition");
        let (category, create) = match (kind, definition) {
            (ObjectKind::View, Some(definition)) => (
                DdlCategory::View,
                format!("CREATE OR REPLACE VIEW {qualified}{options} AS\n{definition}"),
            ),
            (ObjectKind::MaterializedView, Some(definition)) => (
                DdlCategory::View,
                format!("CREATE MATERIALIZED VIEW {qualified}{options} AS\n{definition}"),
            ),
            (ObjectKind::Index, Some(definition)) => (DdlCategory::Index, definition),
            (ObjectKind::View | ObjectKind::MaterializedView | ObjectKind::Index, None) => continue,
            _ => {
                let columns = columns.remove(&name).unwrap_or_default();
                let Some(mut text) = create_table(row, &qualified, &columns, &options) else {
                    continue;
                };
                for constraint in constraints
                    .remove(&row.get::<_, u32>("oid"))
                    .unwrap_or_default()
                {
                    text.push_str(&format!("\nALTER TABLE {qualified} {constraint}"));
                }
                (DdlCategory::Table, text)
            }
        };
        objects.push(entry(category, kind, relations, row, create));
    }

    for row in &list(ROUTINES, "pg_catalog.pg_proc", "'e', 'i'").await? {
        let (Some(definition), Some(arguments)) = (
            row.get::<_, Option<String>>("definition"),
            row.get::<_, Option<String>>("arguments"),
        ) else {
            continue;
        };
        let mut routine = entry(
            DdlCategory::Routine,
            ObjectKind::Function,
            routines,
            row,
            definition,
        );
        routine.drop_statement = canonical_drop_statement(
            ObjectKind::Function,
            schema,
            &routine.name,
            Some(&arguments),
        );
        if row.get("is_procedure") {
            routine.drop_statement =
                routine
                    .drop_statement
                    .replacen("DROP FUNCTION", "DROP PROCEDURE", 1);
        }
        objects.push(routine);
    }

    let mut place = BTreeMap::new();
    for (index, object) in objects.iter().enumerate() {
        place.insert(object.id, index);
    }
    let (classes, oids): (Vec<u32>, Vec<u32>) = objects.iter().map(|object| object.id).unzip();
    for row in &client.query(LATE, &[&oids]).await.map_err(failed)? {
        if let (Some(index), Some(stage), Some(statement)) = (
            place.get(&(relations, row.get("owner"))),
            DdlStage::from_label(row.get("stage")),
            row.get("statement"),
        ) {
            objects[*index].late_statements.push((stage, statement));
        }
    }
    let mut outside = BTreeSet::new();
    for row in &client
        .query(&format!("{PARTS}{NEEDS}"), &[&classes, &oids])
        .await
        .map_err(failed)?
    {
        let needed: (u32, u32) = (row.get("needed_class"), row.get("needed"));
        if !place.contains_key(&needed) {
            outside.extend(row.get::<_, Option<String>>("label"));
        } else if row.get("is_part") {
            objects[place[&(row.get("owner_class"), row.get("owner"))]]
                .needs
                .insert(needed);
        }
    }
    for row in &client
        .query(&format!("{PARTS}{COMMENTS}"), &[&classes, &oids])
        .await
        .map_err(failed)?
    {
        let (Some(kind), Some(identity)) = (
            row.get::<_, Option<String>>("kind"),
            row.get::<_, Option<String>>("identity"),
        ) else {
            continue;
        };
        let named = match kind.as_str() {
            "domain constraint" => format!("CONSTRAINT {}", row.get::<_, &str>("on_domain")),
            "table constraint" => format!("CONSTRAINT {identity}"),
            "statistics object" => format!("STATISTICS {identity}"),
            "composite type" => format!("TYPE {identity}"),
            kind if kind.ends_with(" column") => format!("COLUMN {identity}"),
            kind => format!("{} {identity}", kind.to_uppercase()),
        };
        let text = quote_literal(row.get("description"));
        objects[place[&(row.get("owner_class"), row.get("owner"))]]
            .late_statements
            .push((DdlStage::Comment, format!("COMMENT ON {named} IS {text}")));
    }
    let not_written = client
        .query(NOT_WRITTEN, &[&schema, &object])
        .await
        .map_err(failed)?
        .iter()
        .filter_map(|row| row.get(0))
        .collect();

    // What is still there now was there for every statement above. The rest goes.
    let gone: BTreeSet<(u32, u32)> = client
        .query(
            "SELECT o.class, o.oid FROM ROWS FROM (pg_catalog.unnest($1::oid[]), \
                 pg_catalog.unnest($2::oid[])) AS o(class, oid) \
             WHERE pg_catalog.pg_describe_object(o.class, o.oid, 0) IS NULL",
            &[&classes, &oids],
        )
        .await
        .map_err(failed)?
        .iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect();
    objects.retain(|object| !gone.contains(&object.id));

    Ok(DdlBundle {
        schema: schema.to_owned(),
        target_object: object.map(str::to_owned),
        objects,
        truncated_from: None,
        not_written,
        needs_outside: outside.into_iter().collect(),
    }
    .bounded())
}

/// ` WITH (...)` from the `name=value` pairs of `pg_class.reloptions`.
fn storage_options(options: &[String]) -> String {
    if options.is_empty() {
        return String::new();
    }
    let options: Vec<String> = options
        .iter()
        .map(|option| {
            let (name, value) = option.split_once('=').unwrap_or((option, "true"));
            format!("{name}={}", quote_literal(value))
        })
        .collect();
    format!(" WITH ({})", options.join(", "))
}

/// `None` for a partition that was dropped, whose bound nobody knows any more.
fn create_table(
    row: &tokio_postgres::Row,
    qualified: &str,
    columns: &[super::metadata::ColumnRow],
    options: &str,
) -> Option<String> {
    let parents: Vec<String> = row.get("parents");
    let server: Option<String> = row.get("server");
    let mut text = format!(
        "CREATE {}TABLE {qualified}",
        match (&server, row.get("unlogged")) {
            (Some(_), _) => "FOREIGN ",
            (None, true) => "UNLOGGED ",
            (None, false) => "",
        }
    );
    if row.get("is_partition") {
        text.push_str(&format!(
            " PARTITION OF {} {}",
            parents.join(", "),
            row.get::<_, Option<&str>>("bound")?
        ));
    } else {
        let own: Vec<(String, String)> = columns
            .iter()
            .filter(|row| row.is_local)
            .map(|row| (quote_identifier(&row.column.name), row.column.clause()))
            .collect();
        let width = own
            .iter()
            .map(|(name, _)| name.chars().count())
            .max()
            .unwrap_or(0);
        let lines: Vec<String> = own
            .iter()
            .map(|(name, clause)| format!("\n    {name:width$} {clause}"))
            .collect();
        text.push_str(&format!(" ({}\n)", lines.join(",")));
        if !parents.is_empty() {
            text.push_str(&format!(" INHERITS ({})", parents.join(", ")));
        }
    }
    if let Some(key) = row.get::<_, Option<String>>("partition_key") {
        text.push_str(&format!(" PARTITION BY {key}"));
    }
    if let Some(server) = server {
        text.push_str(&format!(" {server}"));
    }
    text.push_str(options);
    text.push_str(";\n");
    Some(text)
}
