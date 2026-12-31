# ER Diagram Editor

A Rust desktop application for manually drawing entity-relationship diagrams.

## Run

Install the Rust toolchain, then run:

```text
cargo run
```

The application uses upstream egui and winit and renders with the OpenGL backend.
Cargo needs access to the pinned GridCraft engine repository when it is not cached.

## Source organization

Tests and test-only helpers must live in separate workspace crates, not in the
production crates:

- `crates\er-diagrams-tests` tests the application library.
- `crates\logical-grid-tests` tests the grid library.

The test crates depend on the real compiled libraries; they do not recompile
copies of production source. Their development dependencies explicitly enable
the libraries' unstable `test-support` features for implementation-level checks.
Normal builds do not enable these features or expose the internal support
namespaces. The application's normal library entry point is `run`; the grid
retains its small worksheet API.

Run all tests with `cargo test` or `cargo test --workspace`. Run one suite with
`cargo test -p er-diagrams-tests` or `cargo test -p logical-grid-tests`.
`cargo build -p er-diagrams --bin er-diagrams` builds the application without
test support. Do not add test modules, `#[cfg(test)]` helpers or test source files
to either production crate.

## Windows release package

The manually triggered **Build, sign, and publish Windows release** workflow
builds the version in `Cargo.toml`, packages the executable with the SpatiaLite
and Firebird runtime directories, signs the ZIP, and publishes the ZIP and its
`.minisig` signature as a GitHub release.

Before running the workflow, create an unencrypted Minisign package keypair
outside the repository and configure the full secret-key file contents as the
`ER_DIAGRAMS_MINISIGN_SECRET_KEY` Actions repository secret. Keep the private
key out of the repository. The public key belongs in the signed app catalog.

To package a local Windows x64 release build, run
`.\scripts\package-windows.ps1 -Version v0.1.0`. The package is written to
`dist`; the script refuses to overwrite an existing archive.

## Features

The **Logical grid** tab shows the open design's tables in a read-only,
GridCraft-formatted worksheet. Each row lists the table name, outgoing and
incoming foreign-key relationships and column count. **Key tables** counts
distinct other tables referenced by foreign-key relationships on primary-key
columns; self-references are excluded.
**Articulation level** is the increase in the number of connected components
when the table is removed, or zero when it is not an articulation point.
It treats relationships as undirected; duplicate links and self-links do not
change connectivity. Each relationship in the incoming and outgoing counts
counts once, including self-references and multiple relationships between the
same tables. Edit the design in the canvas;
the grid refreshes when its data changes. Use the dropdown in each header to
sort or filter the view; search the value list and use OK or Cancel to apply
or discard filter changes. Spreadsheet formatting is not yet editable.
Use **Columns** to hide, show, and reorder columns. These changes affect the
view, not the diagram. Select cells by click, drag, or arrow keys; hold Shift
to extend a selection. Header resizing and header context menus are not available.
The grid uses installed spreadsheet fonts when available and egui's bundled
fonts as a fallback; appearance and character coverage can vary by system.

**Export to Excel** saves the currently visible, sorted rows as an editable
`.xlsx` workbook, with table formatting and Excel filter controls. Column order,
widths, and hidden state are retained in the workbook. Rows excluded by the
current grid filters are not included in the exported workbook.

The **Logical Model** tab contains the diagram canvas and table inspector.
Logical diagram canvases have a light blue background; physical diagram
canvases have a light green background.
The selected tab shows a close control; closing a design tab leaves its diagram
and layout unchanged. Right-click **Logical model** in the explorer and choose
**Show full** to reopen Logical Model; the action is disabled while it is
already open. The **View** menu reopens closed design tabs.
Right-click a physical model and choose **Show full** to open its own editable
physical design tab. Its close control is shown only while selected. Closing a
tab retains its edits in the current diagram; save the diagram to persist them.
Unsaved diagram changes are confirmed before exiting.
Choose **Notation** in the toolbar to switch between **Crow's Foot** and
**IDEF1X**; the choice is saved with each diagram. Crow's Foot uses one/many
bars, forks and optionality circles. IDEF1X uses square independent entities,
rounded dependent entities, names above key/non-key compartments, child-end
dots and optional-parent diamonds. Identifying relationships (foreign keys
included in the child's primary key) are solid; non-identifying ones are dashed.
Required versus optional parents follows foreign-key nullability. Child
cardinality defaults to zero-or-many, or zero-or-one when the foreign key is the
sole primary-key column (shown as `Z` in IDEF1X). Other uniqueness constraints
and minimum child counts are not modeled yet. Switching notation does not
change tables, keys or relationships.
The **Connections** dropdown selects **Orthogonal** (the default), **Straight**
or **Curved** for both design views. The choice is saved with the diagram and
supports Undo/Redo. Straight and curved connectors run directly between column
endpoints when clear. If a table obstructs them, they follow an obstacle-avoiding
route instead; curved detours use wider bends where space permits, narrowing them
near tables to avoid collisions. Self-links remain orthogonal.

Orthogonal connectors route around entities with clearance where possible.
Routing balances path length with a bend penalty to prefer simpler connectors
over short zigzags, and removes redundant points along straight runs.
Overlapping tables can prevent a clear route; moving them apart allows rerouting.
Routing runs in the background and is reused between redraws. Geometry changes
invalidate only connectors attached to changed tables or crossed by a new or
moved/resized table (including routing clearance). Unaffected paths stay fixed,
even while affected connectors reroute. Moving an obstacle away does not
reoptimize existing detours. Existing connectors remain visible while replacement
routes are calculated; newly created connectors appear once their route is ready.
Saved diagrams retain the displayed connector routes separately for Logical
and Columnar views. Reopening preserves them; moving or resizing connected
tables, changing their columns or placing an obstacle over a route may reroute
the affected connectors.
Use the fixed command strip to the left of Navigation for **Select**, **Select
column**, **Link**, **Hand**, and **Add table**. Hover over an icon to see its
name. Use **Select** to drag tables, or **Select column** to highlight columns
on the canvas and in the table inspector. Ctrl-click toggles individual columns;
Shift-click selects a range in the same table. Drag the selection to reorder it;
crossing the divider changes primary-key membership for the selected columns.
Press **Delete** to remove them and their relationships, or use a column's
right-click menu to remove that column. With **Select column** active, clicking
a table header also shows that table in the inspector. View diagrams support
Select and Hand only.
Use **Ctrl+C** to copy selected columns, select a destination table, and press
**Ctrl+V** to paste them as non-key columns. Conflicting names receive a numeric
suffix; identity settings are retained, but relationships are not copied.
Imported computed columns and defaults cannot be copied safely. SQLite identity
columns cannot be pasted because they must remain primary keys.
Click a relationship line in either design view to highlight it and show
both tables and their columns as read-only details in the inspector, with the referenced table first.
The linked columns are marked with an arrow. Drag a rectangle from an empty area of the canvas to select all tables
it touches, then drag any selected table to move the group. Click an empty area
to clear the selection. Connectors whose endpoints are both selected move with
the group without changing shape during the drag; they may reroute after release.
Press **Delete** to remove selected tables and their
relationships after confirmation; Cancel or Escape leaves them unchanged.
Use the **Selection** menu to select **disconnected** tables (no incoming or
outgoing relationships, regardless of key columns), or select tables by their
**header color**. These replace the current selection. **Select children**
adds all descendants of the selected tables; **Select direct children** adds
only their immediate children. A child is a table whose foreign key references
the parent. Both child commands keep the starting tables selected.
**Select all connected** expands the selection to its complete connected groups,
following relationships in both directions. With nothing selected, it selects
every table with an incoming or outgoing relationship.
Choose **Standard**, **Lookup**, **Subtype**, or **Join** from **Table type**
in its inspector. Non-standard types show the corresponding badge in the diagram
header. These are mutually
exclusive manual designations; they do not change the table's columns,
relationships, or generated database schema. The marking is saved and retained
on refresh for matching tables. **Select marked lookup tables** selects Lookup
tables regardless of their connections. Logical and physical model snapshots
retain their own markings.

For a lookup table with exactly one primary-key column, enable **Sync key** to
name that column `<TableName>_Id` and keep it in sync when the table is renamed.
Referencing columns are renamed only when their names exactly matched the old
key name; custom names are preserved. Turn off **Sync key** before changing or
removing the primary key. Disabling it or unmarking the lookup table keeps the
current names. Name conflicts prevent synchronization rather than overwriting
existing columns. These renames change the model schema and may require review
when refreshing from a database.

For a lookup table, enable **Specified values** to enter rows in the grid.
Type in the blank bottom row to add it.
Each cell is plain text; right-click it to set SQL NULL or an empty string,
which are different values. Rows are saved with the diagram and retained
when the option is disabled. PostgreSQL table and model scripts include the
enabled rows as INSERT statements after the table definitions. PostgreSQL
converts the entered text to each column's type; values must satisfy its
constraints. Enable **Identity** for a logical INTEGER column or a PostgreSQL
smallint, integer, or bigint column to generate its values automatically.
Identity cells are shown as generated and omitted from INSERTs; existing cell
values are retained if identity is later disabled. Identity columns cannot
allow NULL. PostgreSQL is the first supported scripting target for modeled
identity columns. Other generated and sequence-backed columns are not yet
supported for specified rows. Rows in the same table are inserted in their
displayed order; referenced rows must already exist. Multi-table scripts
cannot currently include specified rows from cyclically dependent tables.
Other database systems
report an error rather than omit enabled rows. Refresh preserves values for
matching columns and refuses to discard them if a table or column disappears
or a column type changes.

The separate topology-based **Select lookup tables** command replaces the selection with tables connected to exactly
one distinct other table, in either direction. Multiple relationships to the
same table count once; self-links and disconnected tables do not count.
**Select independent lookup tables** selects those referenced by their only
neighbor; **Select dependent lookup tables** selects those that reference their
only neighbor. If two tables reference each other, each qualifies for both.
**Select no foreign keys** replaces the selection with tables referenced by
other tables that do not themselves reference any table (including themselves).
Disconnected tables are excluded.
The **Align objects** controls align two or more selected tables to the edges or
centers of their combined bounds, one axis at a time.
**Distribute objects** evenly spaces the chosen edges or centers of three or
more selected tables, keeping the outer anchor positions fixed where possible.
If distribution would move a table above or left of the canvas origin, the
selection shifts just enough to remain on the canvas. Hover over each icon for
its action.
**Stack vertically** arranges selected tables in a left-aligned column;
**Stack horizontally** arranges them in a top-aligned row. Both require two or
more tables and leave a gap of two column-row heights (44 canvas units) between
table edges. Stacking starts at the selection's top-left corner and preserves
top-to-bottom or left-to-right order respectively. Other tables are not moved.
**Stack parent/child** arranges only the selected tables in dependency columns:
roots in column 0, each child one column after its deepest selected parent.
Tables stack vertically within each column with the same two-row-height gaps.
Only relationships between selected tables affect the layout. Circularly
dependent tables share a column; self-references do not add a level.
**Auto arrange** applies a layered layout to the selection, or to the whole
diagram when nothing is selected. It orders dependency layers using repeated
parent/child barycenter sweeps to reduce crossings, centers shorter columns,
and separates disconnected groups. Cycles share a layer. Columns have a full
table-width gap between their edges. Unselected entities stay fixed; the
arranged group shifts right if necessary to avoid them.
This is an on-demand layout, not continuous automatic rearrangement, and does
not infer business-domain groups or guarantee a crossing-free diagram.
**Grouped layouts** offers grid, row, and column arrangements inspired by
erlayout's split arrangements. It groups connected tables up to the chosen
maximum (15 by default) and applies the existing layout within each group.
Groups from the same connected component stay together in their own region;
disconnected components and isolated tables are placed separately, with larger
components first. For a selection, connectivity is evaluated within that selection.
Unlike erlayout's split diagrams, all tables and cross-group relationships
remain visible. These are heuristics, not erlayout's exact solver; column
order is unchanged. Logical layouts affect the selection or the whole diagram
if nothing is selected; Columnar layouts affect the whole Columnar design.
Use **Undo** (**Ctrl+Z**) and **Redo** (**Ctrl+Y** or **Ctrl+Shift+Z**) in the
toolbar to revert diagram edits, including layouts, movement, colors, table and
column changes, relationships, imports, and confirmed deletions. A continuous
drag or text-editing session is grouped into one diagram action. While a text
field is focused, keyboard undo belongs to that field. Selection, zoom, panning,
and application settings are not diagram undo actions. New edits clear Redo.
History lasts for the current editing session and resets when a diagram is
opened. Undo does not change saved files until you save again.
Delete in a text-editing field edits text instead.
Use the **Header color** palette to set the header color
of all selected tables; colors are saved with the diagram. Select a single table
to rename it and edit its columns
in the grid. Edit names directly and choose a database-independent logical type
from the type dropdown. The dropdown also contains a custom-type field for
types not in the list. TEXT and BINARY have an optional **Length** (maximum
characters or bytes respectively); blank or 0 means unspecified. Lengths are
saved with the diagram and displayed as `TEXT(100)` or `BINARY(100)`.
Changing a column's type clears its previous length.
Existing type strings are preserved, including
database-specific types, until edited. Use the checkboxes to mark primary keys
and allow nulls. The grid scrolls horizontally in a narrow panel.
The inspector initially sizes itself to fit the grid and can also be resized by
dragging its left edge.
In the Relationships section, choose a source column and a referenced table and
column, then add the relationship. Source columns are marked FK on the diagram.
Primary-key columns appear above a dividing rule; all other columns, including
foreign keys that are not primary keys, appear below it. Removing a table or
column also removes its relationships.
Choose **File > Settings > Appearance > Key style** to switch between the
default **Text** markers (PK/FK) and **Icon** markers: a vertical gold key for
primary keys, a horizontal blue key for foreign keys, and both for PK/FK columns.
This application-wide preference is remembered across restarts, not per diagram.
The table info panel shows **Dependency depth**: disconnected tables are 0,
connected tables with no foreign keys are 1, and other tables are one greater
than the highest depth among the tables they reference. Self-references are
ignored entirely (a table with only self-references is 0). Multi-table cycles
and tables depending on them display **Cyclic**. The metric updates from current
relationships and is not stored separately.

To create a foreign key automatically, choose **Link**, click the referenced
primary-key table, then click the table that will contain the foreign key. The
referenced table must have a primary key; all its key columns are included in
one foreign-key constraint, including for composite keys. A matching non-primary
column in the second table is reused if its type matches; otherwise, the key
name and type are used to create a column. If the matching column is itself a
primary key, a separate `<table>_<key>` column is created, with a numeric suffix
if needed. Click the same table twice for a self-reference. Press Escape or
switch tools to cancel a pending link. The existing relationship controls remain
available for connecting existing columns.
Removing a relationship in a composite foreign key removes the entire constraint.
Each composite foreign key is drawn as one connector by default. In Properties,
select **Show multiple connectors** for a relationship to draw its individual
column mappings separately. The setting is saved with the relationship.

Select one or more tables and press **Ctrl+C** and **Ctrl+V** to copy and paste
them within or between diagrams and models. Only relationships whose two tables
are selected are copied. When columns are selected, **Ctrl+C** copies the columns
instead. Pasted tables are selected, and conflicting names gain
an `_1`, `_2`, etc. suffix. Logical types are converted when pasting into a
physical model. Incompatible native types or metadata are rejected rather than
discarded; imported native metadata that cannot safely be renamed also prevents
a conflicting paste. View-designer diagrams can be copied from but not pasted
into because they are derived from SQL. The system clipboard contains the
copied table definitions.

The inspector's **Clipboard** tab keeps copied columns and tables across
sessions. Each entry shows its columns in a read-only properties grid. Use
**Select** to reuse an entry; a blue border marks the current entry, and new
copies become current.
Pinned patterns appear above unpinned entries; each group is ordered by most
recent copy. Pin frequently used patterns to keep them, or remove entries you
no longer need.
Up to 50 unpinned entries are retained. Paste selected columns with **Ctrl+V**
or by right-clicking a table header and choosing **Paste columns**. Column
paste uses the selected history entry rather than the system clipboard; text
fields continue to use the system clipboard. Selecting a table entry copies it
to the system clipboard for table paste. Clipboard history is stored locally
in plaintext in application settings and may include copied lookup values.

Use **File > New** to start a blank diagram. Before exiting or replacing a
diagram with unsaved changes, choose **Save**, **Save As**, **Don't Save**, or **Cancel**;
Save is the default. Query text that cannot be restored and open transactions
require separate confirmation; running queries must finish before replacing a
diagram. Use **Save** or **Save as** to store a diagram as JSON, and **Open**
to restore it later. On startup, the editor reopens the most recently opened or saved diagram.
Only saved changes are restored. If that file is unavailable, the editor starts
with an empty diagram and reports the error. The application remembers its
window size and position between launches; the first launch uses 1280 x 800.
Diagram files include a numeric format version, currently 0. Unversioned
prerelease files and files with a newer unsupported version are rejected.
Future format migrations will run in memory when opening a file; the file is
not rewritten until saved.
On Windows, startup checks the window against the current monitor's usable area
(excluding the taskbar). Off-screen or oversized windows are moved/resized to
fit, and tiny restored windows are enlarged where the display permits.
The canvas is scrollable in both
directions. Use the bottom-left zoom dropdown to choose a percentage, **Fit all**,
or **Fit selection**. The fit options are available when the diagram or
selection contains tables. Zoom and canvas position are saved with the diagram
and restored when it opens. Older diagrams without view settings open at 100%.
Use the **Hand** tool to drag the canvas without moving tables, or hold
**Space** over either design canvas to use the hand temporarily. In Hand mode,
the mouse wheel zooms around the pointer; in other modes it scrolls the canvas.
Space remains available for typing when a text field is focused.

## Columnar design

The **Columnar** design tab provides a separate layout of the same tables and
relationships. Alternating blue table lanes and pale connection lanes form a
striped background. Tables snap horizontally into table lanes and move freely
vertically; group dragging keeps the selected tables in table lanes. The
other tables in a destination lane move as needed on drop, leaving at least
two table-header heights between tables. When necessary, a dropped table can
also move down to make room above the top of the canvas. The
logical layout is unchanged, and columnar positions are saved in the diagram
and support Undo/Redo. Layout toolbar actions affect the active layout.
In Columnar, **Auto arrange** always arranges the whole design: disconnected
tables are in depth 0, referenced roots in depth 1, and other tables follow
their deepest referenced parent. Self-references are ignored. Circularly
dependent tables share a column and their dependents follow it; those
columns represent a grouped layout depth rather than the inspector's
**Cyclic** depth value. Tables in each column are stacked without overlap.
New columnar tables are placed without overlapping existing tables in their
lane. Connection lanes are reserved for future layered routing; connectors
currently retain the existing routing algorithm, not lane restrictions.

## Model explorer

The resizable **Model explorer** on the left can be collapsed with **<** and
reopened with **>**. Use the bottom **Models**, **Servers**, and **Folders**
tabs to switch between model trees, saved server connections, and database files.
In **Folders**, browse for a folder or enter an absolute local or network-share
path. Added folders are remembered. Expand their subfolders to find files with
supported database extensions (SQLite `.db`, `.sqlite`, and `.sqlite3`,
Microsoft Access `.mdb` and `.accdb`, DuckDB `.duckdb` and `.ddb`, and
GlueSQL Redb `.redb`);
extension matches are candidates and are checked when opened.
Right-click a database file and choose **Create diagram** to review its schema.
Right-click a folder to refresh it, or remove an added folder from the list
without deleting its files. Directory links are not followed.

Access schema import and the simple query forms `SELECT * FROM [table]`,
`SELECT COUNT(*) FROM [table]` and `SELECT [column], ... FROM [table]` on local
tables use a read-only Rust reader, without an Access driver, until the query
tab opens a driver connection. Linked-table queries and other SQL require the
Microsoft Access ODBC driver matching the application architecture on Windows.
Password-protected files prompt for a password when imported or first queried.
The password stays in memory for the current application session and is not
stored in the diagram or settings; enter it again after restarting the app.
Right-click an imported actual database and choose **Query** to open a query
tab. Saved SELECT and UNION queries appear under Views with SQL reconstructed
from the Access file; check reconstructed SQL before relying on it. Other saved
query types are not imported. Linked tables are imported from cached schema
metadata when available; their external data is not copied, and their table
definitions cannot be recreated from this file. **Script tables** generates
table and index DDL for unchanged imports, including AutoNumber fields, keys
and referential-integrity relationships, and also scripts modeled tables.
Calculated fields are imported with their declared result types, but Access
table DDL cannot recreate them. Complex attachment, multi-value and version
history fields are represented by their underlying integer IDs. Imported tables
with these fields, unsupported DDL properties or edits fail explicitly rather
than producing incomplete definitions. These unsupported table features also
produce import warnings and prevent refresh from treating the schema as complete.
Scripts contain no data or saved queries;
full creation scripts are unavailable when saved queries are present. Saved-query
SQL is reconstructed for inspection, but cannot be emitted as `CREATE VIEW` DDL;
use **Open definition** to review or execute the query. Ordinary indexes retain
their ascending/descending order, uniqueness and NULL handling; descending
primary keys and indexes combining both NULL-handling options are rejected.
Close other Access connections before a native read: the reader checks for
Access lock files and file changes, but cannot provide a transactional snapshot
against software that modifies the database without using Access locking.

GlueSQL support currently imports declared tables, columns and keys from existing
GlueSQL 0.21 Redb storage files (`.redb`). It does not create or migrate files:
older GlueSQL storage formats must be migrated separately with GlueSQL tools,
after making a backup. Redb may require exclusive access to the file. Schemaless
tables cannot be imported. Primary and unique constraints, literal defaults, and
foreign-key names and actions are retained, as are reproducible index
expressions. Redb does not reliably recreate index sort direction, and GlueSQL
does not retain primary/unique constraint names; these,
ambiguous index directions, index expressions that cannot be reproduced, default expressions
that cannot be reproduced,
engine settings, comments, and potentially generated foreign-key names produce
warnings and prevent refresh.
Row counts scan the selected table in the background. Query tabs execute SQL
supported by GlueSQL, including changes to the database. Each execution opens
the file separately; transactions must begin and commit or roll back within
that execution. An unfinished transaction is rolled back, while earlier
autocommitted statements are not undone if a later statement fails. The GlueSQL
engine materializes query results before the display limits are applied; use
`LIMIT` for large queries. Modeled schemas and unchanged imports without
warnings can be scripted. Imports with omitted or ambiguous schema metadata,
and edited imported snapshots, are rejected rather than scripted incompletely.
Sled storage is not supported.

Local Turso database files can be selected explicitly using **Turso (local)**;
the Folders explorer also recognizes `.turso` candidates. Because Turso and
SQLite use overlapping file extensions, `.db`, `.sqlite`, and `.sqlite3`
files in Folders remain SQLite candidates rather than being identified as
Turso. Local Turso uses the pre-release Turso 0.9 engine. Query tabs can change
database files and accept one statement at a time. Statements containing
internal semicolons must be understood by the local SQL parser. Transactions
persist across query executions and are rolled back when the connection closes.
Schema import
includes declared columns, primary keys, foreign-key relationships and views.
Defaults, check constraints, indexes, unique constraints, and foreign-key names
and actions are retained when their metadata can be identified. Generated-column
expressions, table-trigger definitions, and STRICT/WITHOUT ROWID table options
are also retained; triggers on other objects and ambiguous declarations produce
warnings.
Relationship declarations do not establish whether foreign-key enforcement is
enabled for other database connections. Unsupported or ambiguous declarations
produce warnings and disable refresh and imported-table scripting. Modeled
schemas and unchanged imported tables without warnings can be scripted; edits
to imported native table definitions are rejected to avoid recreating stale DDL.
Re-import older models to apply the incomplete-metadata scripting guard.

Remote Turso Database is available through **New server connection**: select
**Turso (remote)** and enter the database URL, a display name, and an auth
token. This is separate from **libSQL (remote)**; choose the entry matching
the database engine. URLs may use `turso://`, `libsql://`, or `https://`
without credentials, paths or query parameters. HTTP is allowed only for
`127.0.0.1`; server-directed requests to another origin are rejected.
Save tokens in the encrypted vault; exported connection files contain plaintext
tokens. Use a read-only token for database-side write protection.

Remote Turso uses the same schema importer and refresh restrictions as local
Turso. Query tabs accept one statement per execution and can
change data or schema if the token permits writes. A session is retained across
executions, so transactions and savepoints can span statements. Closing the
session rolls back an open transaction if the server receives the close request.
Displayed results are limited.
Connection checks time out after 30 seconds; imports and queries time out
after 120 seconds. A failed or timed-out query may already have changed the
database, and an open transaction may remain until the server session expires;
verify its state before retrying. If an import is interrupted, its server-side transaction
may remain open until the session expires. Modeled schemas and unchanged
imported tables without warnings can be scripted; edits to imported native
table definitions are rejected to avoid recreating stale DDL.

Remote libSQL is available through **New server connection**: select
**libSQL (remote)**, enter a `libsql://` or `https://` database URL, a display
name, and an authentication token. Save the connection in the encrypted vault
to use it again; connection exports contain plaintext tokens. The URL must not
contain credentials, a path, or query parameters. Plain HTTP is permitted only
for `127.0.0.1`. Server-directed requests to a different origin are rejected.
Import uses the shared SQLite-compatible metadata reader and blocks refresh
while constraint coverage is incomplete. Query tabs accept one statement at a
time. They can change the database if the
token permits writes; use a read-only token for database-side write protection.
Transactions can span executions, but transaction state after a row-returning
query is unknown. Modeled schemas and unchanged imported tables without
warnings can be scripted; edits to imported native table definitions are
rejected to avoid recreating stale DDL.
Connection checks time out after 30 seconds; schema imports and queries time
out after 120 seconds. A query timeout disconnects the session and the next
query reconnects. Failed or timed-out queries may already have changed data, and
an open server-side transaction may remain until the session expires. If a schema
import times out, its server-side transaction may also remain open until expiry.

For remote Turso and libSQL, as for local Turso, compound statements with
internal semicolons must be recognized by the local SQL parser. The libSQL
driver also applies its own SQL parsing before sending a statement.

SurrealDB 4.x servers can be inspected through **New server connection** using
an HTTPS server URL, namespace, database, and root username and password.
HTTP is accepted only for `127.0.0.1`. The password is stored in the encrypted
vault; exported connections contain plaintext passwords. Server redirects
are not followed. Import reads declared top-level fields, relation tables and
native view definitions, but does not infer foreign keys or sample schemaless
data. Native SurrealQL view definitions can be inspected, but the SQL view
designer does not support them. Nested fields, graph semantics, indexes and events are not fully
represented; warnings disable refresh. Declared scalar and optional scalar
types, including 4.x sized numbers and date/time types, are mapped to
approximate logical types while their native types are retained. Fields are
conservatively marked nullable. Modeled schemas and unchanged imported tables
can be scripted when their schema mode and field metadata are available;
unsupported or ambiguous imports and edited snapshots are rejected. Schemaless
tables and non-table database metadata produce warnings because their complete
contents are not represented. Default 4.x table and field permissions and empty
migration state are recognized; non-default permissions and recorded migrations
still block faithful scripting. Active live queries are runtime state, not schema.
Unchanged schemaless tables with known type and complete declared metadata can
be scripted without their data or undeclared fields. Schemafull and schemaless
relation tables with simple, explicitly constrained endpoints can also be
scripted, including lightweight relations without additional fields. Their
graph relationships are not drawn, so refresh remains incomplete. Database
compatibility levels are retained as prerequisites in table scripts but must
be configured separately; they also prevent complete refresh. Import uses
multiple stateless requests and does not guarantee an atomic metadata snapshot.
Modeled relational keys and relationships are
rejected rather than silently omitted from scripts. Table names
requiring quotes can be imported, except names with backticks, backslashes,
control characters, or leading or trailing whitespace; skipped tables produce
warnings. Query tabs execute SurrealQL, including multiple statements and
statements that change data or schema, with
the privileges of the connection. Each execution is a stateless HTTP request:
variables and transactions do not persist between executions, so include an
entire transaction in one request. Results are limited to 10,000 displayed rows
and an 8 MiB HTTP response. A timeout, connection failure, or oversized response
can occur after changes have been applied; check the database before retrying.
Local embedded databases are not yet supported. The import uses
SurrealDB's internal `INFO ... STRUCTURE` output, which upstream documents as
subject to change; unsupported metadata formats produce an error.

DuckDB support uses an embedded engine and does not require a separate server.
Import reads schemas (including empty schemas), enum types, supported scalar,
struct, union, map, list and fixed-size array type aliases, tables, columns,
defaults, comments, keys, relationships, indexes, views, and sequences; query
tabs execute one statement at a time and can modify
data and schema. DuckDB's native parser
accepts additional SQL that the generic parser cannot classify. Statement
validation uses a separate in-memory parser without session-loaded parser
extensions, so extension-specific syntax may still be rejected.
Transactions persist across executions and roll back when the connection closes;
transaction state is tracked from successful transaction-control statements and
is unknown after statements not classified by the generic parser until a
recognized transaction-control statement succeeds.
DuckDB schema scripts recreate schemas, enum types, supported scalar, struct, union, map,
list and array type aliases,
tables, views, defaults, generated columns,
table and column comments, keys, foreign keys, UNIQUE and CHECK constraints,
indexes, and sequences. Data is not included. Column-based indexes are rebuilt
from their imported columns and follow modeled column renames; expression indexes are replayed from stored DDL
and require the original table and columns to remain unchanged. CHECK and
generated-column expressions block scripting if an imported column was renamed
or removed. Composite primary-key column order and foreign-key column groupings
are retained and checked when a newly created file is re-imported. Models
imported before primary-key ordering was recorded use table column order;
re-import them to recover the original key order. Full-schema and view-folder
scripts order views by dependency. Table-folder scripts also order tables by
foreign-key dependency and reject cycles; selected-table scripts require their
referenced tables to exist. Table scripts preserve existing schemas.
Table and view schemas and names are stored separately; each identifier may
contain dots.
Enum labels and their order are preserved. DuckDB exposes column types as
resolved definitions rather than their original named-type references, so a
recreated column uses the resolved type rather than the named alias. Scalar
aliases are recreated using their resolved built-in type; alias-to-alias
dependencies are not retained. Struct and union aliases support named fields
containing supported scalar, enum, struct, union, map, list and fixed-size array
types. Nested enum definitions retain their labels and ordering.
Supported scalars include `BIT`, `BIGNUM` (including resolved `VARINT` aliases),
`JSON`, `VARIANT`, and `TIME_NS`.
Map keys and values can use supported types, including nested complex types.
Lists and arrays allow up to 32 dimensions, with fixed dimensions of 1 through
100,000; complex-type nesting is limited to 32 levels. Other unsupported types
are retained as catalog entries and make the import incomplete. Full-schema scripting
and verification refuse to omit those entries. Models imported before scalar
alias definitions were supported must be re-imported to recover them.
DuckDB scalar macros with no parameters and a body made from literals, casts to
supported built-in types, and supported arithmetic, comparison, boolean, or
string-concatenation operators can be imported and scripted when their
definitions and schema are unchanged. Other macros and
user-defined functions are reported as incomplete: the function catalog does
not expose complete macro signatures, including parameter defaults.
Round-trip comparison tokenizes stored SQL, ignoring formatting between tokens
while preserving whitespace inside string literals and quoted identifiers. It
also checks that table columns remain in their modeled order.
View definitions must be parseable CREATE VIEW statements; referenced tables
and views must be in the model. Unqualified references resolve in `main` and
are rejected when another schema contains an object with the same name, because
the original search path is not retained. CTEs may shadow modeled view names
when their own and earlier CTE definitions do not reference the shadowed name
without a schema; ambiguous cases remain blocked. Table functions, cyclic
dependencies, and unsupported references also block view scripting. Sequence
options are preserved, and advanced sequences are recreated and verified at
their next value; an exhausted non-cycling sequence cannot be recreated.
Sequence names and schema names can contain dots; individually scripting a
sequence is blocked if its displayed qualified name is ambiguous.
The Tables folder context menu on a DuckDB
physical model can create a new `.duckdb` file, write the model, re-import it,
and verify that the schema matches. The verified database is staged in the
destination directory and published without replacing an existing file; the
destination filesystem must support hard links. An existing target write-ahead
log also blocks creation. As with other database file operations, avoid concurrent
external changes to the target and its sidecar files.
For the shared `.db` extension, Folders checks the file header for DuckDB;
other `.db` files are treated as SQLite candidates.
DuckDB file locking can prevent opening a
database that another process is writing.
The server explorer groups
saved connections by database type, then server and databases visible to that
server login. Database-type headings have distinctive pictogram icons.
Expanding a server discovers its databases; right-click the server
and choose **Refresh databases** to reload the list. Connection errors appear
under the server node and are logged. Discovery retries failures twice; use
**Refresh databases** to retry again after that.
Built-in system databases are hidden by default; enable **Show system databases**
in Server Explorer to display them. The filter uses the standard database names
for each database type and applies only to the explorer list.
Right-click a server and choose **Remove server connection** to remove that saved
connection and its credentials after confirmation. This does not delete the server,
databases, or diagrams. Multiple saved connections can refer to the same server;
remove an unwanted duplicate without affecting the others.
Connection names are scoped to the database type, so servers of different
types can share a name without replacing each other.

**Export connections...** writes the saved connections, including passwords,
to a human-editable TOML file. **The export is plaintext:** store it privately
and delete it when it is no longer needed. For example:

```toml
[[server]]
name = "Laurelin"
type = "SQL Server"
host = "Laurelin"
port = 1433
authentication = "integrated"
trust_server_certificate = false

[[server]]
name = "Asgard"
type = "PostgreSQL"
host = "Asgard"
port = 5432
authentication = "password"
username = "postgres"
password = 'paste-password-here'
ssl_mode = "prefer"
```

MySQL and MariaDB use `type = "MySQL"` and `type = "MariaDB"`; SQL Server
also supports password authentication. ClickHouse uses `type = "ClickHouse"`
and its HTTP port (normally 8123). For password authentication the password
field is required (it can be empty). A TOML single-quoted string works for most
passwords; use a double-quoted string with TOML escaping for a single quote or
newline. Optional `database` sets the discovery database, `ca_file` supplies a
certificate authority, and `trust_server_certificate` disables certificate
identity verification. For PostgreSQL, MySQL and MariaDB, `ssl_mode` is
`"disable"`, `"prefer"` (the default), or `"require"`.

ClickHouse uses `"disable"` for HTTP or `"require"` for HTTPS (the default);
it does not automatically downgrade from HTTPS. HTTP transmits credentials and
data unencrypted, so use HTTPS on untrusted networks.
Firebird uses `type = "Firebird"` and requires a server-side `database` path
or alias; TLS certificate options and `ssl_mode` do not apply.

**Import connections...** requires an unlocked vault. It adds new entries without
connecting, skips unchanged entries, and validates changed entries against the
live server before replacing them. The new connection must see every database
visible to the old connection, including system databases. If the old connection
fails, a working new connection can replace it. Entries omitted from the file are
never deleted. Results and any rejected changes are reported after import.
For SQL Server, PostgreSQL, MySQL, MariaDB and ClickHouse, a successful login records the
server's IP address locally. If hostname resolution later fails, the last
successful IP for that host and port is tried; if it fails too, the error is
reported. The original hostname remains in use for authentication and TLS
certificate verification. A cached IP can become stale, so prefer validated TLS
to verify the server's identity.
Select a database with a click, or right-click it and choose **Create diagram**
to import its schema using the saved credentials. Use **New server connection...**
to add a server. Unlock the credentials vault to see saved servers.
SQLite files are not yet saved as server connections.

Right-click a model and choose **Close** to remove it from the current diagram.
If the diagram has unsaved changes, confirmation is required. Closing does not
delete the database or the saved diagram file; save the diagram to persist the
removal. The independent logical model canvas is not removed.

The Model explorer displays the current diagram's filename above its trees, or
**Untitled diagram** before it is saved. The explorer's **Logical Model** tree
lists the live canvas tables separately from imported model snapshots. Select a design table there to open its editable
properties; the list updates as tables change. Expand the tree if it is collapsed.
Right-click **Logical Model** and choose **Create physical models...** to generate
one or more DBMS-specific physical models under the design. Regeneration uses the
current logical model. If any selected database cannot be generated, none are added.
On reopening an older diagram, a matching snapshot with the default generated
name and no attached databases is moved under the design; save to retain the change.

Each import creates an expandable database tree containing
one **Logical model** and **Physical models**, with at most one physical model
per DBMS. Each physical model can contain multiple named actual databases, such
as UAT and production, each with its own connection.
Click any tree node to highlight it and show its details in the right-hand pane.
Selecting a logical or actual table also selects its matching name in the logical
design, if present. Physical table nodes never select a logical table; when their
own physical tab is active, they select that physical table by identity. Other node selections
clear the canvas table selection. Right-click a database or actual database name
and choose **Rename** to edit it in the tree.
These independent snapshots are saved inside the diagram file. Browsing does not
switch the canvas, and logical canvas edits do not synchronize into the snapshots.
To update a logical snapshot after editing, right-click **Logical
model**, choose **Update logical from design...**, and confirm replacement with
the entire canvas.
Existing physical models remain unchanged.

Each logical, physical and loaded Actual database schema also has a
**Decomposition** folder. It groups the full schema into islands connected by
relationships in either direction, labeled **Island 1 (table count)**, etc.,
followed by **Disconnected tables**. Expand an island to browse its tables;
click its name to edit it in the right-hand pane. Logical and physical island
names are independent and saved with the diagram. Actual database island names
are session-only and reset when its schema is refreshed.

Inside each island, **Cycle groups** lists strongly connected groups as
**Cycle group 1 (table count)**, etc., followed by **Non-cyclic tables**.
Tables belong to the same cycle group only when each can reach all the others
through directed foreign-key relationships. A self-referencing table is a
single-table cycle group; a table merely depending on a cycle is not part of
that group. Expand a group to select its tables in the open design.

SQL Server table imports preserve schema and table names separately, including
names containing dots. Logical snapshots use the reviewed import definitions. Database physical
snapshots retain native column types, including SQL Server lengths, precision
and scale. Right-click **Physical models** to generate additional SQLite or
SQL Server physical models from the logical snapshot. Unsupported logical types are reported
instead of silently mapped. Generation preserves relationships and does not
change the logical snapshot. Right-click a physical model and choose
**Show full** to edit that physical design using the canvas, table and relationship
inspector, selection, layout, and undo/redo. Native types can be typed directly
or selected from a database-specific dropdown. When the table ID and name and
the column name match the logical model, compatible choices appear first. Choices are
alphabetical within each section. Native types are not coerced into logical
types; include precision and scale in the native type.
Under **File > Settings > DBMS**, select a native type mapping profile. US and
International are read-only; enter a name and select **Create copy** to create
an editable profile from the selected saved profile. Edit its mappings per DBMS
and select **Save mappings**. Use the trash icon to delete a custom profile;
if it was selected for creation, the selection returns to International.
Custom mappings preserve logical lengths and
decimal precision when supported, otherwise generation reports an error.
The mapping grid separates native types from default **Size**, **Precision**,
and **Scale**. SQL Server `time`, `datetime2`, and `datetimeoffset` support
fractional-seconds precision from 0 to 7, and `float` supports precision from
1 to 53. PostgreSQL time, timestamp, and interval and MySQL/MariaDB time,
datetime, and timestamp support precision from 0 to 6. Blank precision uses the
database default. The creation dialog's **Use size** option is enabled by default
and remembered across sessions. Turning it off omits mapping defaults; explicit
logical sizes and decimal parameters still take precedence. If a database
requires an omitted parameter, the generated physical model marks the affected
columns red until corrected; the logical model is unchanged.
Right-click a physical table header and choose **Update from logical** to
synchronize that table's columns, primary-key membership, and nullability. Compatible native types
and existing parameters are retained; missing parameters and new or incompatible
types use the selected mapping profile. Removed columns also lose their lookup
values and relationships. Columns with different names are treated as separate,
even when their IDs match, so a logical rename removes the old physical column.
Blank logical TEXT and BINARY lengths do not cause an otherwise compatible
unsized physical type to be treated as different.
Imported columns with native metadata must be removed manually. A matching table
or a table with no logical counterpart disables the action.
When several physical tables are selected, right-click one of them to update the
selection together. Tables without logical counterparts are skipped; if any
remaining update fails, no tables are changed.
In column selection mode, right-click a physical column to update just that
column, or the selected columns in the same table. Columns without logical
counterparts are skipped and counted in the menu; no columns are added or removed.
Use **Update logical from physical** on a physical table or selected columns
to synchronize in the other direction. The physical model is unchanged, and
compatible logical types and existing parameters are retained. The whole-model
action on an individual physical model also adds missing tables and relationships
while retaining logical-only tables and relationships not attached to removed
columns. Table updates remove logical columns absent from the physical table;
column updates do not add or remove columns. Updates apply immediately and can
be undone; unsupported native-to-logical mappings report an error.
The US and International profiles currently differ only for SQL Server TEXT:
US uses `varchar(max)` and International uses `nvarchar(max)`. Other DBMSs use
the same native mappings for both choices. The **Create physical models** dialog
uses the chosen profile and remembers the selection across application sessions.
Existing models are unchanged until updated. Logical-to-physical pastes use
the legacy saved DBMS mappings; existing custom mappings are available as a
profile named **User default**. ROWVERSION remains automatic because it can
require database-specific triggers.
The **Database creation** section also provides PostgreSQL encoding and locale,
SQL Server collation, MySQL and MariaDB character set and collation settings,
Firebird default character set and collation, Access DAO collating order, and
SQLite encoding.
Unspecified values are left to the database's defaulting rules; the target
database determines which values and combinations are available. These settings are
captured only when a physical model is first generated, and are not changed by
later settings edits or updates from the logical model.
ClickHouse stores strings as bytes rather than using a database-wide encoding;
its `ORDER BY` expressions can specify collation independently.
SQLite collations are specified per column or expression, not for the database.
Local Turso uses UTF-8 and specifies collation per column or expression.
DuckDB text is UTF-8; its default collation is a running database-instance
setting, not a persistent database-file setting. GlueSQL Redb does not expose
database-wide encoding or collation creation settings. Remote libSQL encoding
and provisioning depend on the provider. SurrealDB supports Unicode strings
and can apply collation in `ORDER BY`.
SQL Server alias types retain their qualified name for scripting. Refresh also
captures their underlying type and inherited length; the inspector shows that
length read-only because it belongs to the alias definition, not the column.
Selecting a physical table shows its native column grid in the right inspector.
Selecting an actual database table shows read-only metadata, without column
removal or schema-editing controls.
All table details use the same `TableDetails` component, configured with type
rules, editing permission, and a model/table-scoped widget ID. The component
returns edit actions; the owning editor applies them through its existing history
and deletion-confirmation workflows. Simply displaying a table does not change it.
Logical table rows in the explorer are editable. Changes target that model's
logical schema by model index and table ID, never an independent canvas table
with the same name. Table deletion requires confirmation; edits support undo/redo
and persist when the diagram file is saved. Actual database metadata stays read-only.
The inspector identifies the selected model and whether its details are logical,
physical, or actual; an explorer selection can differ from the active canvas tab.
Logical details use database-independent types, including in relationship
inspection. SQL Server aliases map through their underlying type on import or
refresh (for example, `[dbo].[Name]` backed by `nvarchar(50)` becomes logical
`TEXT` with length 50). Physical and actual details retain the native alias;
their tooltip explains the declared alias, underlying type, and inherited length.
SQL Server `rowversion` and its `timestamp` synonym import as logical
`ROWVERSION`. SQL Server generation uses its native `rowversion`; PostgreSQL
generation uses a non-nullable `bigint` and a trigger that sets it on insert and
increments it on update. MySQL and MariaDB use a `bigint` and triggers for the
same behavior. These are per-row counters, not SQL Server's database-wide
counter. Other databases currently report an error instead of losing automatic
versioning. Refreshing a physical model with generated row-version triggers is
not yet supported because the trigger cannot currently be verified safely.
Logical type tooltips explain logical semantics instead. Unresolved legacy or
custom native types in logical data are explicitly flagged, not silently guessed.
Each physical design has independent positions, zoom, connector routes, notation,
and connection style, saved in the diagram. An imported legacy snapshot whose
tables all overlap is initially arranged when first opened. Changes affect only
the saved physical design, never an actual database or the logical schema.
The physical canvas status bar shows its captured database creation settings
and DBMS-specific encoding or collation behavior. Unspecified values are shown
as database defaults; older models or imports without captured properties show
settings as not captured. SQL Server, PostgreSQL, MySQL, MariaDB and Firebird
imports capture the source database's collation or locale and applicable
character set. These are saved model settings, not live database properties.
Their selectors provide common choices and custom values; supported combinations
depend on the target server. Access imports the file's sort-order ID and version
when present, and its selector offers DAO collating orders for new databases.
Choosing a value for an older or imported model enables database creation
scripting for it; this does not change the existing database. Refreshing the
imported model rereads captured properties without replacing explicit creation
settings. PostgreSQL preserves imported locale providers, provider locales, and
ICU rules when creation settings are edited. ICU and builtin providers require
PostgreSQL 15 and 17 respectively; ICU rules require PostgreSQL 16. The target
server must support the selected locale and encoding. Clear incompatible
provider locale or ICU rules before switching providers.
Right-click a physical model and choose **Generate creation text** to open its
DBMS-specific table creation script in an editable query tab with SQL syntax
coloring, **Copy**, and **Save as...**. The light-theme SQL editor uses SSMS-style
colors: blue keywords and types, black identifiers and numbers, grey operators,
green comments, and red strings. It uses the current physical design and
never executes automatically. If exactly one SQL Server database is attached,
the tab uses that source for explicit execution; otherwise it is an offline script
tab. Script text and its tab title are restored with other query tabs when query
restoration is enabled.
The script includes modeled tables, columns, primary keys and foreign keys.
New database imports retain composite foreign-key groupings and generate the
referenced unique keys when needed. Other unique keys and database objects are
not represented. For older snapshots that lack constraint groupings, creation
text reads the one attached database and matches complete foreign keys by table
and column name without changing the model. If the database cannot be reached,
the match is ambiguous, or multiple databases are attached, reimport the intended
database to recover those constraints.
SQL Server user-defined types must already exist in the target database.

For newly generated PostgreSQL, SQL Server, MySQL, MariaDB and ClickHouse physical
models, creation text starts with `CREATE DATABASE`, using the logical model name and
captured database settings. Execute that statement outside a transaction, then
connect to the new database and uncomment the separate object section before
executing it. Full creation is rejected when the model contains objects not yet
supported by that script. MySQL and MariaDB also reject tables qualified with a
different database name. Existing and imported physical models retain their
previous behavior.
ClickHouse executes the object section one statement at a time, using a connection
configured for the new database.
For a newly generated SQLite model, create and connect to a new, uninitialized
database file separately, then uncomment and run the generated statements in
order. SQLite cannot change its encoding after initialization and silently
ignores attempts to do so. The filename is selected separately.
For a newly generated local Turso model, create and connect to a new Turso file
separately, then uncomment and run the generated statements one at a time.
For a newly generated Firebird model, replace the path or alias placeholder and
create the database using Firebird isql or another creation-capable client. The
application's query tab requires an existing database. Connect to the new database,
then uncomment and execute the object statements individually. A default collation
requires a default character set, and availability depends on the target server.
DuckDB files must be created with a DuckDB client; GlueSQL Redb files must be
initialized separately with GlueSQL 0.21 `RedbStorage::new`. For Access, create
the file in Microsoft Access or DAO; when a DAO collating order is selected,
the script includes a VBA example for creating a new `.accdb` file. Connect to
the new file before uncommenting the object statements.
Remote libSQL and Turso databases are provisioned through their provider or
server administration tools; Turso Cloud can create a Turso database with
`turso db create <database-name> --tursodb`. Connect to the new database before
uncommenting the object statements. SurrealDB scripts provide a separate
`DEFINE DATABASE` step for an existing namespace, then require a connection to
the new database. File and remote provisioning cannot be performed by the
generated SQL alone. These full creation scripts reject imported tables and
other modeled objects they cannot faithfully recreate; individual and folder
scripts retain their existing scope.

Generated SQL and native type details quote identifiers **only when needed** by
default: `dbo.Name`, but `[ schema 2].Name` or `dbo.[Order]`. Change this under
**File > Settings > Query Editor > Identifier quoting** to **Always quote
identifiers**. SQL Server uses brackets; SQLite uses double quotes. Required
quoting and escaping are never disabled. The preference does not rewrite saved
queries, imported expressions/dependency scripts, or stored model names.
For SQL Server tables with separate schema and table fields, generated table,
key, index, and constraint names quote each component independently. Stored
trigger SQL cannot yet be safely scripted after using separate table-name fields.

For a more complete table script, right-click **Tables** under a physical model
or an actual database and choose **Script tables**. This is separate from
**Generate creation text**. A physical collection scripts its current edited
snapshot; an actual collection reads fresh definitions from that database.
Both use the same DBMS-specific generator and open an editable query tab without
executing anything. Immediately after a SQL Server import, both collections
retain the same table definitions.

Individual physical/actual tables, views and indexes also have right-click
**Script table**, **Script view** and **Script index** commands. Right-click either
**Indexes** folder to script its indexes, or **Views** to script stored view
definitions. Scripts open in editable query tabs and are never run automatically.
Single-table scripts retain outgoing foreign keys without creating their referenced
tables. Index-only scripts use `ALTER TABLE ... ADD CONSTRAINT` for primary/unique
constraints and do not create tables; their tables, catalogs, referenced indexes
and filegroups must already exist.
These object commands work offline from the current physical model or the
last-refreshed actual snapshot, explicitly marked in actual scripts. They do not
re-read the database (unlike the actual **Tables > Script tables** command).
Unsupported definitions produce an error rather than an incomplete script.
Table-expression dependencies on the same table (for example, CHECK expressions
that reference its columns) do not require full database scripting. Repeated
external-object dependencies are reported once per referenced object. Refresh
older snapshots to replace previously stored dependency warnings.
SQL Server physical/actual trees also show **Check constraints** beside Tables
and under each table. Select a constraint to inspect its expression and state;
right-click it or its folder to script just those checks. Enabled/disabled,
trusted/untrusted and `NOT FOR REPLICATION` settings are preserved.
The local checker recognizes `CHECK`/`NOCHECK CONSTRAINT` state statements
and `CHECK NOT FOR REPLICATION` definitions.
Referenced tables and expression dependencies must already exist. Imported expressions
are not rewritten after column renames/deletions; scripting reports an error.
**Default constraints** are also listed beside Tables and under each SQL Server
table. Inspect their target column and stored expression, or script a single
default or a folder using `ALTER TABLE ... ADD CONSTRAINT ... DEFAULT ... FOR ...`.
These scripts work offline, require existing tables/columns and expression
dependencies, and never execute automatically. Missing definitions or deleted/
renamed columns produce an error. The local checker recognizes the generated
syntax and still reports malformed expressions and missing `FOR` targets.
**Foreign keys** have the same individual/folder scripting and inspection commands.
Scripts preserve ordered composite-column mappings, delete/update actions,
`NOT FOR REPLICATION`, enabled/disabled and trusted/untrusted state. Source and
referenced tables and referenced primary/unique keys must already exist; they
are not created by foreign-key-only scripts. Missing or inconsistent mappings,
deleted columns and incompatible types report errors instead of partial scripts.
Generated statements, including replication and state clauses, are covered by
the local syntax checker.
**Key constraints** separately lists imported primary-key and UNIQUE constraints,
with single-object and folder scripting under each SQL Server table and beside
Tables. Ordinary unique indexes are not classified as UNIQUE constraints. Scripts
reuse the key/index generator, preserving column order, clustering, index options,
filegroups and disabled state without creating tables.
Physical-model key scripts use stored model data only. Actual-database
**Script key constraint(s)** reads definitions directly from that selected database,
using the table name to resolve newly imported IDs; connection failures do not
fall back to cached definitions. This reads metadata only and does not update the
physical model or execute the generated SQL. Earlier individual object/folder
commands still use their snapshot paths as described above.
**Triggers** lists SQL Server table triggers beside Tables and under each table,
with definition/state inspection and individual/folder scripting. Import or
refresh loads their T-SQL definitions, captured ANSI/quoted-identifier settings,
disabled state, and first/last execution order for INSERT/UPDATE/DELETE.
Physical-model scripts use stored definitions; actual-trigger scripts query that
selected database without modifying the physical model. Older saved snapshots
need a refresh to populate triggers.
Trigger scripts preserve bodies inside separate dynamic SQL batches, restore
execution order and disabled state, and never execute automatically. Target
tables and every dependency referenced by the body must already exist. Encrypted,
CLR-based or inaccessible definitions produce an error rather than an empty
script; renamed tables or renamed/deleted columns also block scripting because
stored bodies cannot be rewritten safely. The local checker covers generated
batch wrappers and enable/disable statements, **not trigger-body validation**.
Table-only scripts remain table-only; they do not add triggers.

**Sequences** lists SQL Server sequences beside Tables, with individual and
folder scripting and an inspector for type, configured start, increment, range,
cycling and cache size. Physical-model scripting uses persisted metadata;
actual-database scripting queries the selected database and never falls back to
cached definitions on failure. Refresh older models to populate sequences.
Creation scripts reproduce configured start values, not current runtime counters,
and do not execute or advance the sequence. Table-only scripts exclude sequences.
Alias/CLR sequence types are not scripted yet; generation reports an explicit
metadata error rather than silently replacing the declared type.

**Synonyms** lists SQL Server synonyms beside Tables, with individual and folder
scripting and an inspector for the target and its scope (local, cross-database or
linked server). Physical-model scripting uses persisted metadata; actual-database
scripting queries the selected database and never falls back to cached
definitions on failure. Refresh older models to populate synonyms. Targets are
re-quoted from their parsed parts (including `db..object` forms); they are
late-bound, so referenced objects are neither checked nor created. Permissions
are not scripted, and table-only scripts exclude synonyms.

**Schemas, user-defined data types, user-defined table types, XML schema
collections, database triggers, partition functions and partition schemes**
appear as SQL Server explorer folders when the model contains such objects, each
with individual and folder scripting plus an inspector. Physical-model scripts use
persisted metadata; actual-database scripts query the selected database with no
cached fallback. Refresh older models to populate them. Owners and permissions
are not scripted, table-type constraint names are system-generated, and partition
schemes require their function and filegroups to exist. Metadata that cannot be
reproduced faithfully (bound rules/defaults, sparse or typed XML table-type
columns, included or non-constraint unique indexes, `IGNORE_DUP_KEY`, CLR
triggers) is reported as an explicit scripting error rather than silently
dropped.

**Stored procedures** lists SQL Server procedures beside Tables, with definition
and captured-setting inspection and individual/folder creation scripting.
Physical-model scripts use persisted definitions; actual-database scripts query
the selected database without cached fallbacks. Refresh older models to populate
procedures. Scripts preserve parameters and bodies inside `EXEC(N'...')`, restore
captured ANSI_NULLS/QUOTED_IDENTIFIER settings, and retain startup configuration.
Unqualified declarations are schema-qualified; ALTER/CREATE OR ALTER declarations
become creation-only scripts. Renamed declarations, encrypted/CLR/inaccessible
definitions, numbered groups and replication-specific settings fail explicitly.
Referenced objects, user-defined types and execution-context users must already
exist; permissions and signatures are not included. Local syntax checking covers
the generated wrappers, **not procedure bodies**. Table-only scripts exclude
procedures.

**Functions** lists SQL Server scalar, inline table-valued and multi-statement
table-valued functions with the same inspection and scripting rules as stored
procedures (physical scripts offline; actual scripts query the database). CLR
functions, encrypted or inaccessible definitions fail explicitly. Functions are
scripted in name order, so referenced objects and types (including schema-bound
dependencies) must already exist. Bodies are not locally syntax-checked.
Table-only scripts exclude functions.

Views-folder scripts require their referenced objects and dependency order to be
reviewed before execution.

SQL Server imports now preserve schemas and alias-type dependencies, identity
seeds/increments, computed expressions, typed XML collections, collations,
ROWGUIDCOL, sparse columns, named defaults and checks, named ordered keys,
rowstore/XML/spatial indexes, included columns and filters, full-text catalogs
and indexes, and foreign-key actions and trust/disabled/replication flags.
Required standalone SQL functions used by table expressions are included in
dependency order. These imported definitions persist with the physical tables.
Index definitions, ordered key/include columns, spatial settings and full-text
metadata are fetched for all user tables in one five-result-set batch, not one
query per table. In a physical or actual table's inspector, **Indexes** lists
the imported definitions; expand an index to inspect its columns, sort order,
uniqueness, filter, options and storage. These details are read-only.
The Model explorer also shows **Indexes** folders under each physical/actual
table and beside **Tables** and **Views** by default. Select an index to inspect
its definition; collection-wide entries include their table name.
Change **File > Settings > Appearance > Index folders in Model explorer** to
show either location or both. The user-editable settings file stores this as
`"index_folder_placement": "Both"` (also `"UnderTables"` or `"BesideTables"`).
This preference does not change model contents; logical models do not display
database-native index folders.
Unsupported index kinds remain listed with explicit scripting limitations rather
than disappearing. Existing snapshots need a database refresh to acquire any
previously omitted definitions.
Empty metadata result sets are preserved, including consecutive empty spatial
or full-text results.

Application errors and database refresh/import, query-session and schema-loading
failures are recorded when the operation fails,
not on repaint, in `errors.jsonl` beside application settings. Each entry contains
a timestamp, application version, operation, database reference and error.
The current and rotated logs are cleared at application startup (not when opening
a diagram or creating a physical-model editor). Expected database failures are
returned as errors and shown in the UI, not panics. Query/transaction-state errors
are recorded once as their worker results arrive.
There is no intentional SQL-text, row-data, credential or verbose tracing capture;
database-provided error messages themselves may contain sensitive literals.
The log is capped at 256 KiB with one 256 KiB previous file
(`errors.previous.jsonl`); individual messages are truncated to 4096 characters.
Use **File > Copy error log** to copy the current log for diagnosis. Database
references and error messages may contain internal names; review before sharing.
Batch-only definitions use `EXEC(N'...')`, not unsupported `GO` separators.
The local syntax checker recognizes SQL Server conditional statements and
parenthesized dynamic `EXEC` expressions without treating their runtime SQL
strings as procedure names.
It also accepts `ALTER TABLE ... WITH CHECK/NOCHECK ADD` constraints and SQL
Server primary/unique-key and rowstore-index `WITH (...) ON [filegroup]` options.
`WITH CHECK` is retained in generated foreign keys to validate existing rows;
it is not a syntax error.
Existing filegroup names are retained; those filegroups must exist in the target.

Table and ordinary column edits are reflected in the physical script. The
command reports an error rather than silently rewriting imported expressions
after column renames/deletions, retaining dangling index references, or changing
computed/identity/typed-XML details incompatibly. Physical **Script tables**
is always offline, including physical models generated from logical models.
Older snapshots without detailed metadata script only their stored modeled
structure, not unknown database-specific definitions. Explicitly refreshing an
attached actual database updates its physical snapshot with richer definitions.
Partitioning, compression, temporal/ledger tables, CLR types, bound rules/defaults,
encrypted/FILESTREAM columns, columnstore indexes, custom full-text stoplists,
selective XML indexes, sequences, cross-database expression dependencies,
and functions requiring other database objects are not supported yet and produce
explicit scripting errors. This is not a full database export: database creation
and settings, data, unrelated views/procedures/functions, triggers, permissions,
and extended properties remain outside this command.

SQLite tables imported or refreshed from an attached SQLite file keep their native
metadata: named constraints, unique constraints, checks, defaults, collations,
generated columns, `AUTOINCREMENT`, `WITHOUT ROWID`/`STRICT`, foreign-key
actions, `MATCH` and deferrability, regular, partial and expression indexes,
triggers and virtual tables. Table scripts rebuild one `CREATE TABLE` per table,
followed by its indexes. SQLite cannot add constraints to an existing table, so
scripting a key, check, default or foreign key produces the owning table's
`CREATE TABLE` statement. Index and trigger SQL, and virtual tables, are
reproduced verbatim while their table and columns keep their imported names.
Tables with `ON CONFLICT` clauses or CREATE TABLE text the editor cannot read
produce scripting errors. SQLite has no sequences, synonyms, procedures or
stored functions. Models imported before native metadata was supported use the
modeled-table generator until they are refreshed.

Physical tables with types rejected by the creation-text generator are marked
red in the diagram and explorer; select a table to see the affected columns and
diagnostics in the inspector. The markers clear as types are corrected. This
checks the modeled type declarations, not the live database or every constraint.
Right-click a physical model and choose **Update from logical model** to immediately update
matching tables and add missing logical tables and relationships. Physical-only
tables and relationships are retained, except relationships attached to removed
columns. Existing layout and actual database connections are preserved. The action
is disabled with **(match)** when no update is needed. Choose **Remove physical model** from the same context
menu to remove that model from the diagram; the action can be undone with Ctrl+Z.
Unspecified decimal precision and scale use the
DBMS default. SQLite type lengths describe the declared type and are not
enforced by SQLite. Generating a physical model does not create database tables;
creation text is generated separately on request.
View definitions are retained as stored SQL, not translated between DBMSs.
Procedures, indexes and other unsupported schema objects are not generated.
A model whose DBMS was not specified retains its existing schema.

Database imports also have a named actual database under their physical model,
with a saved SQLite file location or SQL Server connection reference.
Logical models, physical models and loaded actual databases have a **Views** collection alongside
**Tables**. SQL Server and SQLite imports/refreshes read view names and SQL
definitions. SQL Server views retain schema and view names as separate identifiers;
view-folder scripts order modeled dependencies and stop when that order cannot
be determined safely. Imported SQL Server views also retain their
`ANSI_NULLS` and `QUOTED_IDENTIFIER` module settings. Creation applies them in
nested batches without changing the caller's session settings, including when
creation fails. Changing an imported view's schema or name requires refreshed
settings metadata before scripting. Double-click a view, or right-click it and choose **Open definition**,
to open its SQL in an editable query tab without executing it. Model view
definitions persist in the diagram and open offline; actual views use the latest
explicitly refreshed metadata. Refresh an existing actual database to load views
in older diagrams and populate both model snapshots. Encrypted or
inaccessible definitions report an error rather than opening an empty script.
Editing a query tab does not automatically update the saved view or database.
Views are listed separately, not added as diagram tables or included in
**Script tables**.
Right-click a view and choose **Open as diagram** (also available in its
inspector) to open an auto-arranged subset of its source tables, including tables
used by nested views, CTEs and subqueries. All columns of those tables are shown.
The diagram's **Relationships** control shows database relationships, SQL joins,
or both. SQL joins are purple dashed lines without foreign-key cardinality
symbols; database relationships retain the model's notation. Join lines are
derived only for the designer and are not saved to the model or database.
Direct column equalities in `JOIN ... ON` clauses are shown, including multiple
equalities joined by `AND`. The diagram lists limitations when joins cannot be
represented or resolved, including self-joins, `OR`, `USING`/`NATURAL`, and
unresolved CTE, derived-table or view-column lineage. `WHERE` predicates are
not inspected for joins.
The designer shows a diagram and editable SQL in resizable panes, arranged side
by side or top and bottom; either pane can fill the designer. Each has its own
zoom. **Update diagram** rebuilds the diagram from the edited SQL without saving.
**Save to model** saves the definition to the selected logical or physical model;
for an actual database view it saves to its attached physical model. Save the
diagram file to retain model changes. Neither action modifies the database.
Unsaved SQL is confirmed before closing the designer or replacing the diagram.
The diagram uses the selected snapshot without reconnecting; layout changes
remain isolated. Missing, external, encrypted or unsupported dependencies report
an error rather than silently showing an incomplete subset.
SQL Server labels show the saved server and database, and the port only when
it differs from the default SQL Server port (1433),
along with any custom display name. Connection errors identify that endpoint;
hostname lookup failures require network/name-resolution correction, not new credentials.
Right-click an actual database and choose **Refresh** to read the current schema
in the background and update the logical snapshot and the physical model to
which that database is attached, including views. If either model has definition
edits since the previous import/refresh, confirmation is required before replacing
them; keeping the edits still refreshes the actual database's live metadata.
Layout and header-color changes alone do not prompt, and matching tables retain
their positions and colors. Edit tracking persists when saving the diagram.
Other physical models and the independent logical model canvas are unchanged.
Automatic connection restoration and completion-schema loading update only live
metadata, never model snapshots.
Connections are restored on opening only when connection
restoration is enabled. A failed background refresh is shown beside the affected
actual database, with details on hover or in its inspector and **Retry refresh**;
it does not interrupt opening with a modal dialog or discard saved models/SQL.
The actual database's live cache is session-only; refreshed model snapshots are
saved with the diagram.
SQL Server passwords and usernames remain in the credentials vault. For SQL
authentication, unlock the vault and retain a saved server connection with the matching
name, host and port; Windows authentication uses the current user.
Only non-secret endpoint, authentication-mode and TLS settings are kept in the
diagram. A failed refresh reports the error and retains the last successful
schema, labeled as such.

To add an actual database, right-click its physical model or **Actual databases**
folder and select **Add actual database...**. Choose a SQLite file or an
unlocked, saved SQL Server connection, then save the diagram. Attaching a
source does not import tables or change the logical or physical snapshots;
right-click the actual database and select **Refresh** to update its model snapshots.

For SQL Server, PostgreSQL and SQLite sources, right-click the actual database and
choose **Query**.
Each query tab has its own SQL editor and
connection; press **Execute** or F5 to run the SQL and view results or errors.
The resizable lower pane has **Results** and **Messages** tabs, and its zoom
control changes the SQL editor's text size. Messages show returned-row counts
and completion time in UTC. SQL Server affected-row counts and informational
messages are not available through the current query driver. PostgreSQL
reports affected rows for statements that return no rows; values are shown as
PostgreSQL text, and `NOTICE` messages are not shown. A failed statement closes
the connection, so the server rolls back any open transaction. PostgreSQL tabs
check syntax with a PostgreSQL parser (statement by statement, resuming after
the next semicolon), complete names with double-quoted identifiers, and do not
load other databases' schemas.
The editor provides line numbers, SQL syntax coloring, scrolling and standard
text editing. On Windows, the editor selector also offers **Scintilla (trial)**:
a native, viewport-rendered editor behind a replaceable backend interface. The
default remains **egui editor**. Switching preserves SQL, including Unicode and
line endings, but resets that editor's undo history. Scintilla supplies incremental
SQL coloring, native selection/clipboard/undo, zoom, diagnostic underlines and
lightbulb actions; Ctrl+Space requests schema completion and Ctrl+. opens actions
for the current line. Completion and syntax checking run in background workers.
The native gutter uses a bulb only when actions are available; an error without
a fix uses a red error marker and explicitly says **No automatic fix available**.
Native edits are synchronized before saving, copying or executing SQL, not by
copying the document on every repaint. The trial temporarily hides its native
surface while egui menus or floating windows are open, so it cannot cover them.
Its SQL lexer colors tokens differently from the egui editor's SSMS-style scanner;
the existing local diagnostics and fixes remain shared.
Other platforms retain the egui editor. Windows builds require the MSVC C++
desktop tools and Windows SDK; pinned, permissively licensed Scintilla and SQL
lexer sources are [bundled and statically linked](crates/scintilla-editor/README.md),
with no external editor DLL.

Coloured SQL is rendered without waiting for syntax/quick-action
analysis, which runs on a background worker. The status shows **Checking SQL...**
until current results are available; only then are underlines and lightbulbs
displayed. Edits immediately invalidate old findings, stale worker results are
discarded, and rapid edits are coalesced rather than starting a thread per frame.
Local syntax checking underlines issues in red and recovers at
statement boundaries so repeated errors in subsequent statements are also marked.
SQL Server key index options are checked for both inline `CREATE TABLE`
constraints and separate `ALTER TABLE` statements, including their filegroup clauses.
Semicolons are not required: valid T-SQL statements can follow each other, and
after a syntax failure checking resumes at a semicolon or a later line resembling
a new SQL statement. Guessed line-boundary recovery produces tentative findings.
An unterminated block comment is flagged at its opening `/*`, and checking resumes
at the next line resembling a SQL statement. Findings after that guessed boundary
are explicitly labelled **tentative** and do not offer automatic fixes. The same
line-based recovery is attempted after other tokenizer failures, including
unterminated strings and quoted identifiers. Earlier
syntax findings are retained when tokenization fails. This recovery never inserts
`*/`, changes the document, or changes the SQL sent for execution.
Hover the underline or **Syntax issue** status for details. It uses a partial
SQL Server grammar, does not validate object names or permissions, and may flag
valid SQL Server extensions it does not support. Checks never execute SQL or
block execution; SQL Server remains authoritative.
A lightbulb beside the relevant line opens quick actions: red for syntax errors,
yellow for suggestions. These include validated single-character keyword typo
fixes, uppercase keyword suggestions, and casing corrections for database,
schema, table and column names resolved against loaded schemas. Casing
corrections use simple table and alias resolution; ambiguous names, nested
queries and CTEs may not have suggestions. **Match all column casing** applies
all available column corrections across the editor without changing database,
schema or table names. Actions only change editor text;
they never execute SQL. Some errors have no automatic fix.
Opening a query automatically loads its connected database schema for completion
and casing suggestions. If loading fails, use **Refresh / Connect** in Model
Explorer, or **Retry schema** if the query's source is no longer attached to
the model. For three-part table names, the editor also loads the referenced
database's schema using the same server connection credentials. Access and
metadata permissions still apply; failures are shown with a retry option.
Cross-database schemas are cached per query tab (up to 16) and are not saved.
Typing
the connected database name, a schema, table or column prefix shows suggestions.
Type a table alias and
`.` for its columns, or a schema name and `.` for its tables; use the arrow
keys and Enter or Tab to choose a suggestion, or Escape to dismiss it.
Completion uses the last successful refresh, not a live schema query, and is
limited to tables and columns in that snapshot. It uses simple FROM/JOIN aliases,
not full SQL parsing, and follows the original database even if SQL changes
the connection's database. Tables whose schema or table name contains a period
are not suggested. Close a query using the X on its tab.
Autocomplete inserts ordinary names without brackets by default. In **File >
Settings > Query Editor**, enable **Wrap names in brackets on autocomplete** to
always bracket them. Names that require delimiters, including reserved words,
are bracketed regardless of the setting.

SQL quick-fix and name-casing suggestions are cached until the text, database
context, or relevant table/column names change; window movement, resizing and
scrolling reuse the cached analysis.
Cross-database reference scanning, graph analysis, import-preview plans and native
type validation also reuse input-keyed caches. Unchanged model/session data and
routing geometry are compared before cloning or rebuilding. Query results draw
only viewport rows, including variable-height multiline values; closed grid
filter menus do not scan their column values.
SQL runs with the connection's database permissions, including permission to
modify data or schema. Query tabs on an attached SQLite file open that file
directly (it is never created if missing) with a 5-second busy timeout; a
failed statement closes the connection, which rolls back an open transaction.
Blob values are shown in hexadecimal. SQL authentication requires the matching saved profile
and an unlocked vault, as for refresh.

Every non-empty execution attempt, including failures, is automatically saved
in `query-history.sqlite3` beside the application settings. Exact SQL text is
deduplicated per server, port and database (per file path for SQLite), with first and latest execution
times in UTC and a run count. Formatting or case changes make a separate entry;
profiles for the same endpoint share history. SQL that changes the active
database is still recorded under the query tab's original database. Open
**Query history...** in a query tab to search that database's history and open
an entry in a new tab. Earlier executions cannot be recovered retroactively.
If history cannot be saved, execution is blocked and an error is shown.

History is stored unencrypted and may contain sensitive SQL literals or
credentials; it is separate from the encrypted credential vault. Results remain
session-only. In **File > Settings >
Security / Credentials**, enable **Restore connections and query tabs on
startup** to save open query text in local settings and reconnect when its saved
diagram reopens, including after starting a new diagram. Query sessions are kept
per diagram until restoration is disabled. SQL text is stored unencrypted and may contain sensitive
information; credentials remain in the encrypted vault. SQL Server authentication
requires the vault to be unlocked or Windows automatic unlock enabled. Restored
queries are never executed automatically; results, session state and open
transactions are not restored. Save the diagram first so its query tabs can be
restored. Restored tabs retain their output-pane height, editor zoom and
Results/Messages selection. Model explorer visibility and width, and the active
design view, are remembered even when query-tab restoration is disabled.
Workspace changes are saved after 300 ms without further workspace changes,
rather than writing settings on every divider-drag repaint. With query-tab
restoration enabled, query text changes use the same delay. Explicit saves and
normal exit save immediately.
Closing a query closes its connection, and a query error also closes the
connection. Open transactions are normally rolled back, but remote sessions
may remain open until expiry if the server does not receive the close request;
earlier statements may already have completed. Wait for running queries
before opening another diagram. Exit confirmation appears for running SQL,
an open transaction, or an unknown transaction state. Transaction state is
checked after successful queries; check failures are reported in Messages and
also warn when closing the query, changing diagrams, or exiting.
The pane does not yet support cancellation,
SSMS `GO` separators, informational messages or affected-row counts. Displayed
results are limited to 10,000 rows, 100 result sets, 512 columns per result set
and 8 MiB of stored result content; individual cells are limited to 16 KiB.
The query still runs to completion when the display limit is reached.

Older diagrams without snapshots get a logical snapshot of their existing
canvas definitions on opening. Their original database location and native
types cannot be recovered automatically; physical models can be generated from
the logical snapshot.

## Import a CSV

Choose **Import > CSV...** and select a UTF-8 CSV file with a header row. The
review screen lets you edit the table name, column names, logical types,
nullability, and primary keys before adding a table to the current diagram.
Resize the review window by dragging its edge or corner; the column list uses
the available space and scrolls when needed. Cancel leaves the diagram unchanged.
Save the diagram to retain the new table;
the CSV's data rows are not imported.
All tables created by an import are selected together, so dragging any selected
table moves the entire imported group.
Clicking a member of a multi-table selection preserves the group. To select one
member for editing, click empty canvas to clear the group, then click the table.
Imported tables are placed in free canvas space with gaps between tables,
without moving existing tables. The canvas automatically expands to fit imported
or moved tables; imports are not limited by the initial canvas size.
The import **Layout** dropdown defaults to **Vertical**, stacking child tables
in a column beside their parent, with deeper descendants in further columns.
Choose **Horizontal** to arrange the imported tables in a row. The complete
layout is placed clear of existing tables and remains selected as a group.

Inference examines all records. Empty or whitespace-only fields indicate
nullable columns. TEXT lengths are suggested from the longest observed value
(Unicode characters, including any surrounding whitespace); they are not
guaranteed limits and can be edited or cleared. Child JSON text fields also
receive length suggestions. All-empty columns leave length unspecified.
All-empty or header-only columns default to text. Integers,
decimal numbers, `true`/`false`, ISO dates (`YYYY-MM-DD`), and US-style dates
(`MM/DD/YYYY`) are recognized; mixed or unrecognized values become text.
Numeric-looking values with leading zeroes remain text. Embedded JSON defaults to
a single text column. For each detected JSON object/array column, check
**Expand** to replace it with a related child table, or use **Select all JSON**.
**Keep all as text** clears those choices. The review lists the resulting tables
and foreign keys before **Add tables** commits the structure.
**Edit child table** sections open by default; each table grid has a thin border.
Use these sections to edit each child's name, columns, logical types,
primary keys and nullability using the same grid as the CSV table. Nested JSON
fields also have **Expand** choices and their own child editors, with
**Select all JSON** and **Keep all as text** available at each level.
Child names are combined with the parent prefix/path; generated foreign keys
follow the reviewed parent keys. Edits are retained when expansion is toggled.
Set **JSON table prefix** to customize generated names: `movies` produces
`movies_genres`, while a blank prefix produces `genres`. It defaults to the
CSV table name; **Use table name** restores that default. Nested tables retain
their parent path, such as `details_tags` without a prefix. The CSV table name
and foreign-key targets are unaffected.

JSON object properties become columns, arrays become child rows, and nested
objects/arrays become further child tables. Missing or null properties are
nullable; scalar arrays use a `value` column. All records contribute to the
inferred structure. Generated tables receive a synthetic `_row_id` primary key
(with a suffix if needed), and foreign keys to their parent. The CSV table keeps
its chosen key, or receives a synthetic key when expansion needs one. JSON `id`
properties remain ordinary attributes: shared entities are not deduplicated into
lookup tables. No actual data rows are imported. Columns containing malformed
JSON, mixed object/scalar elements, nested arrays directly inside arrays, or
fields mixing scalar and nested values remain text, with the reason shown on hover.

A non-empty, unique `id` column is proposed as the primary
key, but all inferred choices can be changed. Inference reflects observed data,
not guaranteed constraints, so review it before adding the table.

## Import JSON

Choose **Import > JSON...** to infer tables from a UTF-8 JSON file. The root
must be an object or an array; its table is named after the file by default.
An object becomes one root record, while an array of objects or scalars becomes
root records. For example, a report object with a `rows` array produces a report
table and a related rows table. Empty arrays have no inferred data columns.

Nested objects and arrays are expanded into related tables by default. The
same review, editing, expansion, prefix and layout controls described above
apply; use **Keep all as text** or uncheck **Expand** to retain nested JSON
as text. JSON tables receive synthetic primary keys and child tables receive
foreign keys. Missing or null properties are nullable; scalar arrays use a
`value` column. Inference examines all records, suggests text lengths, and
recognizes JSON booleans and numbers and date-like strings. JSON `id`
properties are not automatically treated as keys. Review inferred types and
constraints before adding tables. Only the structure is imported, not the data.

Malformed JSON, scalar roots, arrays containing arrays directly, mixed
object/scalar arrays, and fields that mix scalar and nested values cannot be
imported; an error describes the problem. Restructure the file before importing.

## Actual database row counts

Selecting a table under an actual database counts its rows in the background and
shows the result beside its name in the inspector. Counts are exact at the time
of the query, can take time on large tables, and are refreshed by clicking the
table again. A count may fail if the connection lacks permission or the table
requires special query constraints.

## Import SQLite

On Windows x86-64, the app bundles SpatiaLite 5.1.0 and automatically enables it
for SQLite imports and query tabs. This includes spatial functions, SpatiaLite
virtual tables and coordinate transformations; the GPL RTTOPO and GCP features
are not included. Other SQLite extensions are not enabled for SQL to load.
Keep the generated `spatialite` directory beside the executable when distributing
the app, including its `proj.db` and `licenses` directory. The runtime provenance
is documented in `vendor\spatialite\BUILD-INFO.txt`.
SQLite imports and queries are serialized on this platform to protect native
extension state, so a long-running operation can delay another SQLite operation.

SpatiaLite geometry registration and spatial indexes are not yet recreated by
table scripts; scripting such tables reports an error instead of omitting them.
On other platforms, or when another extension is unavailable, the import preview
identifies and omits virtual tables that cannot be inspected. Database refresh
and schema-dependent scripting are blocked while the schema is incomplete.

Choose **Import > SQLite...** and select a SQLite database. Its schema and text
values are read without changing the database; no data rows are imported. Select the tables to
include and review or edit their names, columns, types, keys and nullability.
The layout and group-selection behavior are the same as other imports. Only
foreign keys whose source and target tables are selected are added.
For imports with more than 20 tables, column editors start collapsed; expand
**Edit columns** to review individual tables.

Common SQLite declarations are mapped to logical types for review; for example,
`VARCHAR(50)` becomes `TEXT` with length 50. Unrecognized declarations remain
custom logical types, and the imported physical snapshot retains the original
declarations. Columns with no declared type use BINARY; generated columns are
included as ordinary columns. Primary-key columns are marked non-null in the
diagram even though SQLite permits nulls in some primary keys. Foreign keys
are displayed as individual column links; imported constraint groupings are
retained for creation-text generation.
Views, SQLite internal and virtual-table shadow tables and hidden virtual-table
columns are not imported as tables. Indexes, defaults, checks, triggers,
collations and referential actions are kept as native metadata on the physical
model (see scripting above) and are browsable in Model Explorer. An unresolvable
foreign key is reported rather than silently omitted.

For text columns with no declared length, the review suggests the longest observed text value
in Unicode characters, including whitespace. Empty strings, nulls and non-text
values do not contribute; columns without non-empty text have no suggested
length. The suggestion is not a SQLite constraint and can be edited or cleared.
Reading all text values may take time for large databases.

## Import SQL Server

Choose **Import > SQL Server...**, enter the server host, TCP port (default
1433), and database, then choose Windows authentication (current Windows user)
or SQL Server username and password. Named instances require their actual TCP
port. The connection requires TLS and by default validates the server certificate; if the
server uses a private CA, provide its certificate file in **Additional CA file**.
The host must match the server certificate. No driver installation, environment
variables, certificate-store changes, or system configuration changes are needed.
As a less secure alternative, **Trust server certificate without validation** can
be enabled per connection. TLS remains enabled, but certificate chain and
hostname verification are disabled, making impersonation and interception
possible. The additional CA file is ignored while this option is enabled. Saving
the connection also saves this choice.

After connecting, select and review the accessible tables, columns, declared
keys, lengths and foreign keys before adding them to the diagram. Names include
the SQL Server schema. Composite foreign keys are represented as individual
column links. Physical snapshots retain the detailed SQL Server definitions
described under **Script tables**, including defaults, indexes and constraints.
The logical model remains database-independent.
Only metadata visible to the login is shown, so sufficient metadata permissions
are required. Data rows are not imported.

The opt-in `sql_server_saved_server_view_round_trip` regression uses a saved
connection to create and drop an isolated test database. Set
`ER_DIAGRAMS_TEST_VAULT` to the Windows auto-unlock-enabled vault path and
`ER_DIAGRAMS_TEST_SQL_SERVER_PROFILE` to the saved connection name, then run
`cargo test -p er-diagrams-tests sql_server_saved_server_view_round_trip -- --ignored --nocapture`.
The login needs permission to create and drop databases. The regression checks
table and view import, cross-database view identities, serialization, generated
script execution, dependencies, quoted identifiers, constraints, indexes,
computed columns, defaults, view module settings and query results. It also
checks that successful and failed view creation leave caller settings unchanged.

## Import PostgreSQL

Choose **Import > PostgreSQL...** (or switch **Server type** in the connection
window), enter the host, TCP port (default 5432), database, username and
password. Choose an **SSL mode**: **Require** encrypts the connection and
validates the server certificate (supply **Additional CA file** for a private
CA, or enable **Trust server certificate without validation**); **Prefer** uses
TLS when the server offers it and otherwise connects unencrypted; **Disable**
never uses TLS and is intended only for trusted local servers. Connections are
saved in the same credentials vault as SQL Server connections.

The import reads a read-only snapshot of ordinary and partitioned tables in all
user schemas (partitions themselves are omitted), their columns, primary keys,
foreign keys, and view and materialized-view definitions. Table schema and name
are stored separately and displayed together, for example `public.film`; dots
within either component remain part of that identifier. View and materialized
view schema and object names are also stored separately. PostgreSQL table and
column names that differ only by case remain distinct during import.
Physical snapshots keep the PostgreSQL types
reported by the server, such as `character varying(45)`, `numeric(5,2)`,
`text[]` or enum/domain types like `public.mpaa_rating`; the logical model maps
them to database-independent types (enums, arrays and other special types become
TEXT).

Imports also read native PostgreSQL metadata (PostgreSQL 13 or later): column
defaults, identity and generated columns, collations, partition keys and
partitions, access methods and storage options, indexes (including expression,
partial, INCLUDE and exclusion definitions), unique/check constraints with
NOT VALID and NO INHERIT, deferrable foreign keys, triggers with
ENABLE ALWAYS/REPLICA state, sequences with structured OWNED BY table identities, functions, aggregates,
procedures, schemas, enum/domain/composite types and extensions. The database
explorer shows the same folders as SQL Server (except synonyms), and **Script**
produces native PostgreSQL DDL: table scripts create referenced enums, domains,
composite types and sequences first (guarded with `DO` blocks / `IF NOT EXISTS`),
then partitions, checks, indexes, sequence ownership, foreign keys and
partition-local indexes, constraints and triggers. Indexes and keys are rebuilt
after renames when that is safe; stored trigger, expression-index and
partition SQL is refused after table or column renames. Partition and nested
parent schema names are retained separately from their object names, including
names containing dots or quotes. Unlogged, typed and
inheritance tables, row-level security and ordered-set aggregates are reported
as unsupported. Existing PostgreSQL physical models must be refreshed from the
database to pick up this metadata.
View-folder scripts retain the stored declarations and order modeled view
dependencies conservatively for unqualified references. They reject ambiguous
view identities and circular dependencies; referenced tables, schemas and
other objects must already exist. Imported materialized views retain their
populated or `WITH NO DATA` state; populated views are recreated by evaluating
their query against the target database, not by copying their stored rows.
Scripting rejects populated materialized views that depend on modeled
unpopulated views, including through ordinary views. Materialized-view indexes
are imported by object identity and scripted after their view, including their
stored expressions, predicates, options and explicit tablespaces. Scripts
reject invalid or incomplete indexes and indexes whose view definition or
identity has changed since import. Materialized views also retain their access
method, explicit tablespace, and heap and TOAST storage options. Applying these
properties requires a plain schema-qualified `CREATE MATERIALIZED VIEW ...
AS` declaration; scripts reject incompatible declaration or identity edits.
Customized column statistics targets, storage modes, compression and attribute
options are scripted after creation. They are rejected if the view definition
or identity changes, or if PostgreSQL reports settings that cannot be scripted.
PostgreSQL's internal `pg_attver` column version marker is not a user-settable
option and is not included in scripts.
Materialized-view, column and index comments are also retained and scripted.
The imported owner is scripted after the view and its indexes; the role must
exist and the executing user must be allowed to transfer ownership. Object and
column ACLs and their individual grantors, grantees, privileges and grant options
are retained and scripted, including empty ACLs, PUBLIC grants, and object and
column grant chains rooted in the owner. Replay temporarily selects each
grantor's role, so those roles must already exist and the executor must be
allowed to `SET ROLE` to all of them. The original executor role is restored
on success and failure. Role-membership-dependent chains without a modeled
grant-option path from the owner are rejected.
Execution rejects target default privileges that differ from PostgreSQL's
built-in defaults. It also checks raw ACLs against the structured grants and
verifies the resulting grantors, grantees, scopes, privileges and grant options;
an error rolls back the ACL replay block rather than leaving partial grants.
Run generated scripts in a transaction to make object creation and ACL replay
atomic together. When the
source ACL is default, target default privileges may still differ and must be
reviewed. Other properties are not captured.
The opt-in `postgres_materialized_grants_live_catalog` integration test checks
object and column grant import against PostgreSQL. Set
`ER_DIAGRAMS_POSTGRES_TEST_URL` to a disposable non-TLS test database whose user
can create schemas, then run
`cargo test -p er-diagrams-tests postgres_materialized_grants_live_catalog -- --ignored`.
The test creates its objects inside a transaction and rolls them back.
The opt-in `postgres_disposable_locale_import_and_creation_round_trip` test
creates and drops temporary databases to check libc, ICU, ICU rules, and builtin
locale import and recreation. Use only a disposable local PostgreSQL 17+ server
with ICU support and an `er_locale_test` login with database creation privileges.
Set `ER_DIAGRAMS_POSTGRES_LOCALE_TEST_PORT` and
`ER_DIAGRAMS_POSTGRES_LOCALE_TEST_PASSWORD`, then run
`cargo test -p er-diagrams-tests postgres_disposable_locale_import_and_creation_round_trip -- --ignored`.
The connection uses `127.0.0.1` without TLS.
To check a saved connection without modifying its database, enable Windows
automatic vault unlock, set `ER_DIAGRAMS_TEST_VAULT` to the vault path, and run
`cargo test -p er-diagrams-tests postgres_saved_server_read_only_import -- --ignored --nocapture`.
If more than one saved PostgreSQL connection has a database selected, set
`ER_DIAGRAMS_TEST_POSTGRES_PROFILE` to the desired connection name.
The opt-in `postgres_saved_server_disposable_materialized_acl` test additionally
creates and drops a temporary database on that server; it requires `CREATEDB`
and `CREATEROLE` permissions plus permission to select the fixture roles. It
exercises live ACL import, object and column grant-chain replay, changed
ownership, permission failures, and materialized-view script replay. Temporary
roles are also removed afterward.
PostgreSQL physical models can
also be generated from a logical model and scripted with double-quoted
identifiers; user-defined types referenced by a script must already exist.

To remember a server, enter a server name and choose **Save server connection**
in the connection window. Select **List databases** to discover accessible
databases, then choose a result, or enter a database name manually. The dialog
reports discovery errors and when no databases are visible. Use the eye icon
beside a password field to show or hide its contents. PostgreSQL discovery connects to
the entered database, or `postgres` when blank; SQL Server uses the entered
database, or `master` when blank. Imported databases are remembered under a
matching saved server without duplicating its credentials. Existing saved
profiles retain their original default database.
Create or unlock the credentials vault there; a save
requested while it is locked completes after the vault is opened. You can also
manage the vault under **File > Settings > Security / Credentials**. Choose a
saved profile from **Saved servers** to restore its connection details and
password. Saving a name that already exists updates that profile.
The vault is encrypted with AES-256-GCM using a key derived from the master
password with Argon2id and is stored in the application settings directory.
The master password must be at least 12 bytes and cannot be recovered if
forgotten. To avoid entering it after restarting, enable **Automatically unlock
for this Windows account** when opening the vault or in settings; Windows
protects a copy of the key for that account.
Programs running as the same Windows user can also unlock the vault. Disabling
the checkbox removes that copy from the current vault file. Saved connections
can be deleted in the connection window. Windows authentication does not require
storing a password.

SQLite continues to use the file picker, including accessible mounted shares;
saved filesystem locations are not yet grouped as server-like entries.

## ClickHouse

ClickHouse server connections use its HTTP interface (port 8123 by default);
native TCP port 9000 is not supported. Choose **Disable** SSL for plain HTTP
or **Require** for HTTPS. With HTTP, passwords and data are unencrypted.
Server Explorer lists accessible databases and imports table columns, native
types, view definitions and stored CREATE TABLE statements. ClickHouse sorting
and primary keys do not enforce uniqueness, so they are not imported as
relational primary keys; foreign-key relationships cannot be discovered.
Empty databases and databases containing only views can be inspected. Metadata
is read in separate requests, so concurrent schema changes can produce an
incomplete snapshot; detected inconsistencies prevent complete refresh. Only
objects visible to the connection can be inspected.

Unedited imported tables can be scripted using their stored CREATE TABLE
definitions, preserving engine and sorting options. Changed imported tables
are rejected for scripting rather than silently losing these options. New
modeled tables use `MergeTree ORDER BY tuple()`; review the engine and sorting
key before running the script. Models with relationships or relational primary
keys cannot be scripted as enforced ClickHouse constraints.
If the server does not expose a table or view definition, import reports the
missing metadata and disables refresh rather than presenting the object as
complete.

Query tabs execute one statement per HTTP request; session state and
transactions are not retained between requests. Results are limited to 8 MiB
per HTTP response and the normal query-tab row and cell limits.

## Firebird (in progress)

Firebird server connections use port 3050 by default. Enter the server-side
database path or alias; Firebird does not provide generic database discovery.
The native wire connection does not validate TLS certificates, and wire
encryption depends on server negotiation, so use a trusted network.

The importer has been exercised with Firebird 2.5, 3, 4 and 5 files. It reads
tables, columns, primary and foreign keys, and views. Empty databases and
catalogs containing only non-table objects can also be inspected. Detected
unsupported metadata is reported as import warnings and prevents an incomplete
refresh. Query tabs execute one locally parseable statement at a time and can
change data and schema.
Statements commit individually unless a transaction is opened with `BEGIN`;
`COMMIT` and `ROLLBACK` complete it, and closing the session attempts a rollback.
`INSERT`, `UPDATE` and `DELETE ... RETURNING` show the rows supported by the
connected Firebird version. Older versions can restrict `RETURNING` to a
single row. Transaction options and savepoints are not supported.
A failed commit or rollback can leave the outcome uncertain; verify the database
before retrying. Schema and table scripts preserve imported defaults, computed
and identity columns (including configured identity start and increment),
primary and unique keys, check constraints, foreign-key actions, ordinary
indexes, table SQL security, global temporary table row lifetimes, and
referenced user-defined domains. Required domain definitions are emitted before
their tables; domains can also be scripted separately. Column-level default
overrides on domain-typed columns are retained.
Primary, unique, and foreign key scripts retain user-named backing indexes and
their ascending or descending direction.
If identity start or increment metadata is unavailable, the affected table
remains visible but cannot be scripted faithfully.
Scripts do not include data or views. Imported views and their triggers can be
scripted separately; view column names and `WITH CHECK OPTION` are retained.
User sequences, table, database and DDL triggers, and stored procedures are
imported and can be scripted separately.
Trigger SQL security, enabled state, and firing positions are preserved. User
sequence scripts preserve the current generator value. Firebird versions that do not
expose configured sequence values keep the sequence name visible but reject its
script rather than inventing a start or increment. Supported external and
standalone PSQL functions are imported and can be scripted, including signatures
using supported user-defined domains; create the domain definitions first.
Database exceptions can be scripted before the routines and triggers that use
them. BLOB filter declarations can be scripted, but their external libraries
must be installed separately. Package headers and bodies can be scripted together from the Packages folder;
referenced objects must exist first, and dependency order should be reviewed.
An invalid or unavailable package body blocks scripting that package.
Packaged routines remain visible but cannot be scripted individually.
Engine-based procedures and functions and unsupported function signatures remain
visible but unscriptable; replay requires a compatible external engine and module.
Triggers with unsupported event types or missing source remain visible in the
imported metadata and are rejected when scripting.
Procedures using supported user-defined domains are scripted with the domain
type names; create the domain definitions first. Procedures using unsupported
parameter types or unsupported domains are retained but cannot be scripted.
Procedure parameter `NOT NULL`, collations, and `TYPE OF` domain or
column references are preserved; referenced objects must exist before replay.
Standalone PSQL function input nullability, input and return collations,
and `TYPE OF` domain and column references are also preserved.
Text BLOB function arguments and returns retain their character sets; legacy
external functions use Firebird's separate `BLOB` declaration syntax. BLOB
subtypes and segment sizes are retained for domains, columns, and PSQL routine
signatures.
Routine parameter defaults with missing or inconsistent source metadata are
reported and prevent scripting the affected routine.
Array column and domain dimensions and bounds are preserved, including
multidimensional arrays. Array values in query results are not supported.
Custom collations can be scripted individually or as a group. Table scripts
include their referenced custom collations before domains and tables; create
collations separately before scripting domains or routines. The target must have
the appropriate external collation definitions and compatible ICU versions.
Collations with incomplete or unsupported metadata block dependent scripts.
Imported tables with unsupported native metadata (such as external-table file
bindings) are rejected rather than scripted incompletely. Column collations,
expression indexes, and Firebird 5
partial index predicates are preserved and scripted. A partial index with
unavailable predicate source prevents scripting the affected table. Computed
columns and expression indexes with missing or inconsistent expression
metadata also prevent scripting the affected table. Missing or inconsistent
column defaults and domain default or check sources likewise block scripting
the affected tables or domains. Standalone indexes can also be scripted
individually or as a group against existing tables; constraint backing indexes
are scripted with their constraints. Check constraints can also be scripted
individually or as a group against existing tables, as can column defaults.
Domain defaults are scripted with their domain definitions.
Foreign keys can likewise be scripted separately after their target keys exist.
Primary and unique key constraints can be scripted separately against existing
tables with the necessary `NOT NULL` columns.
Computed-column scripts retain their imported result types, including types
explicitly declared to convert the expression result.
Firebird captures column defaults when a foreign key with `SET DEFAULT` is
created; ensure the current defaults match the original ones before replaying
such a constraint, since the captured values are not reconstructed.
Roles and their system privileges can be scripted. Role memberships are scripted
separately, retaining default roles, admin option, and grantor; create roles
first and review grant order and grantor privileges before replay. The built-in
SYSDBA administrator membership is not scripted. Table and view grants can be
scripted separately, including column privileges and grant options; create
objects first and review grant order and grantor privileges. Automatic owner
privileges are omitted, so changes to owner self-grants must be reviewed manually.
Procedure, function and package `EXECUTE` grants and sequence and exception
`USAGE` grants are also scripted separately, preserving grantees, grantors and
grant options. Create their objects first and review grant ordering and owner
self-grants. Available grant types depend on the Firebird version. Role ownership
and other privilege types are not scripted. Unknown or unavailable imported
privilege metadata blocks scripting and a complete refresh.
Firebird does not support array-typed PSQL parameters or returns. Engine-based
routines are not faithfully scripted.
Automated
server integration requires a configured Firebird server.

On Windows x64, **Import > Firebird file**, Folders, and the attach-database
dialog also open local Firebird 2.5, 3, 4 and 5 `.fdb` files using the bundled
Firebird 2.5.9 embedded runtime and the Firebird 5.0.4 client with Firebird
3.0.14 and 5.0.4 embedded engines.
Other on-disk versions are rejected before opening; connect them through a
compatible Firebird server instead. Keep the `firebird\2.5` and `firebird\5`
directories next to the executable when distributing the application; their
licenses and notices are included there. Firebird 2.5 is end-of-life and no
longer maintained by the Firebird Project. Embedded access uses operating-system
file permissions and SYSDBA privileges, not password authentication. Opening
even to inspect a database can modify it, and query tabs can change its data.
Back up the file first and do not open a file used by a running server. Network
files must be accessed through a Firebird server. The bundled engine currently
requires an ASCII-only file path; use a compatible server for other paths.
Firebird 4 and 5 DECFLOAT columns are represented as logical REAL, and
time-zone columns as logical TIME or DATETIME; native types remain in the
physical model. Earlier Firebird versions and server compatibility across
versions have not yet been verified.

## Code structure

- `src\diagram\mod.rs` exposes the current diagram model. Each struct and enum
  has its own file; `diagram.rs` contains diagram validation and linking behavior,
  and `depth.rs` handles dependency depths. It does not depend on the UI.
- `src\storage.rs` handles diagram JSON and the last-opened-file setting.
- `src\models\mod.rs` exposes imported schema snapshots and credential-free
  database references. Each struct has its own file in `src\models`; enums,
  legacy deserialization data, and graph helpers are separated as well.
  Do not combine multiple structs in one file without explicit permission.
  `src\editor\explorer.rs` displays them and handles
  explicitly requested live schema refreshes.
- `src\dbms\mod.rs` defines how the application reaches database-specific
  code. Each database system has its own module (`sql_server`, `postgres`,
  `sqlite`, `clickhouse`); MySQL and MariaDB share the `mysql` module. These contain dialect rules, scripting, metadata import and
  connection code. Nothing outside `src\dbms` calls into those modules
  directly; it uses these traits instead:
  - `Dialect`: identifier quoting, reserved words, name and type validation,
    logical-to-native type mapping, default schema, SQL parser, syntax
    checking (`check_syntax`), editor highlight keywords and functions, and
    database-specific UI wording (definition access hints, module settings,
    query tab notes).
  - `Scripter: Dialect`: CREATE scripts, selected tables, views and other
    objects.
  - `SchemaImporter`: reads an attached database or connection profile, and
    other databases on the same server when cross-database queries are
    supported.
  - `DatabaseSystem: Scripter + SchemaImporter`: adds `Capabilities`
    (server or file based, detailed metadata, sequences, routines, synonyms,
    query tabs, cross-database queries, integrated authentication, SSL modes,
    file extensions for file-based import) and `query_backend`, which returns the
    `dbms::query::QueryBackend` a query tab runs on. The UI checks these
    capabilities instead of matching on the database type. Query tabs pass
    the system's `Dialect` to syntax checking, highlighting and completion.
    The Import menu offers every file-based system, using its file
    extensions and `file_source`.

  `src\dbms\syntax.rs` holds the shared statement checker and diagnostics;
  each database's `syntax` module supplies its parser dialect and any extra
  rules (SQL Server's T-SQL checks live in `sql_server\syntax\`).
  `DatabaseSource` exposes neutral accessors (`server_address`, `file_path`,
  `profile_name`, `connection_profile`) so the UI never matches on its
  variants. Imported tables keep their native metadata in `Table.native`.

  **MySQL/MariaDB support is preliminary.** Connections, query tabs, table
  and view import, relationships, and basic modeled-table scripting are
  available. Imported, unedited tables can be scripted from their stored
  definitions when foreign keys can be ordered; circular dependencies and
  edited imported tables are rejected rather than scripted incorrectly.
  View-folder scripts now order modeled dependencies and reject mismatched
  declarations, duplicate identities and circular or ambiguous dependencies.
  Stored algorithms, definers, security modes and check options are preserved;
  referenced databases and definer accounts must already exist. Cross-database
  foreign-key targets are imported as schema-qualified dependencies; table
  scripts preserve the child definition but do not recreate those external
  tables.
  The opt-in `mysql_family_saved_server_round_trip` test creates and removes
  isolated databases on both saved servers. Set `ER_DIAGRAMS_TEST_VAULT` to
  the auto-unlock-enabled vault path and, when needed,
  `ER_DIAGRAMS_TEST_MYSQL_PROFILE` and `ER_DIAGRAMS_TEST_MARIADB_PROFILE`
  to the saved connection names. Run
  `cargo test -p er-diagrams-tests mysql_family_saved_server_round_trip -- --ignored --nocapture`.
  The logins need database creation/deletion permissions. The test checks
  generated columns, defaults, checks, foreign keys, indexes, quoted names,
  dependent views, native DDL preservation and query results.
  Individual indexes and index folders can also be scripted from unedited
  imports. Their native table clauses preserve prefix lengths, expressions,
  uniqueness, index types, comments and other server-provided options.
  Target tables must exist and selected indexes must not already exist;
  edited or inconsistent metadata is rejected. The live regression recreates
  a prefix index with an escaped name and verifies the native DDL afterward.
  Primary and unique keys also appear in dedicated key-constraint folders at
  schema and table level, with individual/folder scripting for physical models
  and fresh actual-database imports. Native index clauses preserve composite
  keys, prefix lengths and comments. Ordinary indexes are excluded from key
  selections. Target columns must exist and selected keys must not already
  exist; handle referencing foreign keys separately when dropping keys.
  Individual named checks and foreign keys, and their folders, can also be
  scripted from unedited imports through schema-level and per-table explorer
  folders in physical and actual databases. These folders are enabled
  independently of unsupported detailed-catalog features.
  Native expressions, enforcement options
  and referential actions are preserved. Target tables and referenced keys
  must exist; selected constraints must not already exist. Inline column
  checks are imported but separate or folder scripting rejects them when
  no standalone native constraint clause is available. The live regression
  verifies constraint recreation, enforcement and cascading updates/deletes.
  Table triggers are imported and available through individual and folder
  scripting in physical and actual explorers. Scripts preserve native bodies,
  definers, firing order, SQL modes and UTF-8 creation context. Individual
  ordered triggers require their adjacent trigger to exist; folders recreate
  triggers in firing order. The selected database must have the imported
  default collation, enforced by a preflight guard. Native headers that cannot
  be validated and non-UTF-8 client character sets are rejected rather than
  rewritten. Execute each generated script as one server batch, without
  `DELIMITER` directives. Session settings are restored on success; disconnect
  after errors (query tabs do this automatically). Generated scripts reserve
  `@er_diagrams_module_*` user variables. The live regression checks individual
  and folder replay, compound bodies, ordering, Unicode and context preservation.
  Stored procedures and functions also support import and individual/folder
  scripting, including routine-only databases. Native parameters, return types,
  characteristics, security modes, definers, comments and compound bodies are
  retained with the same UTF-8 creation-context and session-restoration rules
  as triggers. Missing definitions are reported as incomplete imports rather
  than scripted. Selected routines must not exist, and referenced objects
  and definer accounts must exist before invocation; recreate functions before
  invoking procedures that use them. Routine grants are scripted separately.
  Column defaults support individual and folder scripting from unchanged
  imports. Defaults are identified by column name (MySQL/MariaDB do not name
  default constraints). Native expressions and the import session's expression
  context are preserved; `ALTER COLUMN ... SET DEFAULT` replaces an existing
  default without rewriting the column. Special temporal defaults instead use
  the complete native column clause to preserve MySQL's timestamp semantics;
  target columns must retain their imported definitions. The same
  UTF-8, database-collation and session-restoration rules apply.
  MariaDB standalone sequences support import and individual/folder scripting,
  including sequence-only databases. Scripts preserve configured starts,
  increments, bounds, caching, cycling, native types and storage options.
  They restart at the configured start, not the live counter or a cached
  reservation; script sequence grants separately from the privileges folder.
  Create sequences before
  tables or routines whose defaults/bodies reference them. Selected sequences
  must not already exist. MySQL has no standalone sequence objects.
  Visible direct table/view, MariaDB sequence and column privileges are imported from
  `information_schema.TABLE_PRIVILEGES` and `COLUMN_PRIVILEGES`. Their explorer
  folder supports individual/folder scripts for unchanged physical models;
  actual-database scripting reloads the catalog through the selected connection.
  `GRANT` statements retain privilege scope and grant options, but are additive:
  no existing permissions are revoked, and the executing account becomes the
  grantor. Objects must exist in the selected database and recipient accounts
  must already exist on the server.
  Catalog visibility is login-dependent, so this is not a complete security
  backup. Roles, memberships, global grants, partial revokes,
  grant chains and account creation are not reproduced. Anonymous accounts,
  role-only grantees and ambiguous quote/backslash-containing account names are
  rejected rather than guessed. The opt-in live test creates and removes a
  uniquely named, locked test account as well as temporary databases; it requires
  account-management and grant authority. It verifies grant recreation and that
  column grants do not expose ungranted columns. MariaDB whole-sequence grants
  retain table-style privilege names and grant options; column-scoped sequence
  grants are not supported. The explorer privileges folder includes sequences
  when sequence grants are present.
  Direct procedure/function `EXECUTE` and `ALTER ROUTINE` grants are imported
  from `mysql.procs_priv` for the selected database and support separate
  individual/folder scripts in the routine/object privileges explorer folder.
  Reading that catalog requires additional privileges; an access-denied error
  produces an import warning instead of preventing ordinary schema import.
  Other catalog errors remain explicit import failures. These grants are also
  additive, retain grant options, require existing routines and accounts, and
  do not retain the original grantor or reconstruct grant chains. Grant-option-only
  routine entries use `GRANT USAGE ... WITH GRANT OPTION`, without adding
  `EXECUTE` or `ALTER ROUTINE`.
  Direct database-scoped privileges are imported from
  `information_schema.SCHEMA_PRIVILEGES` and have individual/folder scripts in
  the database privileges explorer folder. Wildcard grants are scoped to the
  selected database when scripted; global privileges are not included.
  `%` and `_` in database names are escaped to prevent wildcard expansion in
  database-scoped grants; names containing backslash are rejected as ambiguous.
  The live test also creates and removes a restricted login with a temporary
  server-generated password to verify schema import and the access-denied warning,
  database privilege replay, and that grant-option-only replay does not allow
  routine execution or alteration.
  Non-UTF-8 module/default scripting remains unsupported. Transaction
  state is reported as unknown in query tabs. For self-signed servers, use
  the explicit certificate-trust option or supply a CA certificate; the SSL
  mode also allows disabling TLS for a trusted network.

  `Registry` holds one `Arc<dyn DatabaseSystem>` per `Dbms` and rejects a
  missing or duplicate system. `run()` builds it once and injects it with
  `Editor::startup(registry)`. Child editors share the same `Arc`, and
  background workers clone it. `Dbms` and `DatabaseSource` remain the
  serialized identities stored in diagram files.

  Every database module uses the same layout; leave out files the database
  does not need:
  - `mod.rs`: the unit struct and its trait implementations only.
  - `dialect.rs`: identifier and table-name quoting, type validation and
    reserved words.
  - `query.rs`: the `QueryBackend` for query tabs.
  - `syntax.rs` (or `syntax\mod.rs` with submodules): syntax checking.
  - `import\mod.rs`: connecting and reading tables, columns and keys.
    `import\metadata.rs` reads the detailed native metadata stored on
    imported tables and in the catalog; `import\metadata\indexes.rs` reads
    indexes in every database. SQLite's
    `import\metadata\parse.rs` reads the stored CREATE TABLE text for details
    the pragmas do not report (constraint names, expressions as written).
  - `script\mod.rs`: helpers shared by the scripts. `script\model.rs` creates
    modeled tables that have no imported metadata, `script\table.rs` scripts
    imported tables with their dependencies, and `script\object.rs`
    dispatches `ObjectScript` requests to one file per object type (`index`,
    `check`, `default`, `foreign_key`, `trigger`, `sequence`, `function`,
    `procedure`, `catalog`, ...). A file exists for every object type the
    database supports, even when it only produces a clause: SQLite's
    `check`, `default`, `foreign_key` and `index` build the clauses
    `table.rs` places inside CREATE TABLE. Features unique to one database
    get their own file (SQL Server `fulltext`, SQLite `virtual_table`);
    object types the database lacks (SQLite sequences, routines, synonyms,
    catalog types) have no file and report an unsupported-object error.

  To add a database:
  1. Add a `Dbms` variant (and a `DatabaseSource` variant if it needs new
     connection data).
  2. Create `src\dbms\<name>` with the layout above and a unit struct that
     implements the four traits.
  3. Register it in `Registry::builtin`.
- `src\import\csv.rs` infers a reviewable table structure from CSV records.
  `json.rs` infers JSON files and embedded JSON structure, and `plan.rs`
  constructs related tables and foreign keys before the diagram is changed.
- `src\editor\mod.rs` owns editor state, tool selection, and the application
  shell. `canvas.rs`, `inspector.rs`, and `persistence.rs` handle canvas
  interaction, table editing, and file-dialog workflows respectively.
- Tests are grouped by model and editor behavior alongside these modules.

The canvas still represents one logical model, including legacy or custom
type strings. Explorer logical/physical snapshots are independent of it.
Physical-model editing, target-engine type mappings, synchronization, DDL
generation and full design validation have not yet been added.
