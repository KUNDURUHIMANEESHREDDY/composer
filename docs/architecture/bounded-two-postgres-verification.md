# Bounded two-PostgreSQL acceptance

This verifier adds an optional two_phase contract to the existing
ApplicationPostgresContract used by the staged, independently verified
application pipeline. It is **not** general-purpose distributed transaction
orchestration.

## Preconditions and isolation

- The pre-existing persistent-service contracts, dependency waves and
  independent primary PostgreSQL row expectations must pass first.
- Docker images are selected by immutable, already-installed image IDs.
- Both PostgreSQL servers run as disposable containers, with separate
  tmpfs-backed data directories, a private internal Docker network, no
  published host ports, bounded CPU/RAM and no production connection strings.
- Every transaction uses a verifier-generated ID and fixed SQL operations
  over the reviewed public.state(key,value) table. Caller-supplied SQL
  statements, arbitrary table names and external credentials are unsupported.
- The primary database begins at the independently asserted post-service
  state. The secondary database begins empty.

## Protocol and failure evidence

The verifier performs PREPARE TRANSACTION on the primary instance and
independently checks that it remains uncommitted. With controlled failure
injection enabled, it issues ROLLBACK PREPARED, independently checks that
both databases retain their prior values and rejects the application
transaction without publication.

Otherwise it prepares the second database, checks that **both** prepared
transactions are invisible to normal readers, then commits each prepared
transaction and independently reads both final row sets. It also checks
that neither prepared transaction remains in pg_prepared_xacts. Only then
can the outer application transaction be published.

The live acceptance fixture must demonstrate three distinct outcomes:
an incorrect worker write is rejected; a deliberately interrupted prepare
sequence is rolled back and rejected; and a correct two-instance prepare
and commit passes with a verifier-owned evidence record.

## Important limitations

PostgreSQL two-phase commit by itself does **not** provide a durable
coordinator decision log. A coordinator crash or second-instance failure
*after* the first COMMIT PREPARED can leave an in-doubt transaction or
partial commit. Composer currently fails closed and destroys its disposable
test databases rather than claiming durable recovery. That behavior is
suitable for bounded verification only and is not authorization to use this
protocol against a persistent or production database.

There is no PostgreSQL replication, multi-host cluster, generic transaction
routing, cross-service compensation engine, long-lived durable application
database, or independently demonstrated recovery from coordinator crash.