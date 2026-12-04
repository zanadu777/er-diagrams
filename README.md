# ER Diagram Editor

A Rust desktop application for manually drawing entity-relationship diagrams.

## Run

Install the Rust toolchain, then run:

```text
cargo run
```

The application uses the egui and winit fork revisions pinned in `Cargo.toml`,
matching GridCraft's dependency stack, and renders with the OpenGL backend.
Cargo needs access to those Git repositories when the dependencies are not cached.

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
Use **Columns** to hide, show, and reorder columns; column headers also support
the grid's hide, unhide, and resizing actions. These changes affect the view, not
the diagram.

**Export to Excel** saves the currently visible, sorted rows as an editable
`.xlsx` workbook, with table formatting and Excel filter controls. Column order,
widths, and hidden state are retained in the workbook. Rows excluded by the
current grid filters are not included in the exported workbook.

The **Logical design** tab contains the diagram canvas and table inspector.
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
The **Connections** dropdown selects **Orthogonal** (the default) or
**Straight** for both design views. The choice is saved with the diagram and
supports Undo/Redo. Straight connectors run directly between column endpoints,
including diagonally, and may cross tables; self-links remain orthogonal so
they are visible.

Orthogonal connectors route around entities with clearance where possible.
Routing balances path length with a bend penalty to prefer simpler connectors
over short zigzags, and removes redundant points along straight runs.
Overlapping tables can prevent a clear route; moving them apart allows rerouting.
Routing runs in the background and is reused between redraws. Geometry changes
invalidate only connectors attached to changed tables or crossed by a new or
moved/resized table (including routing clearance). Unaffected paths stay fixed,
even while affected connectors reroute. Moving an obstacle away does not
reoptimize existing detours. Temporary affected connectors may cross tables
until routing finishes.
Add tables using the toolbar and use the **Select** tool to drag them around the
canvas. Drag a rectangle from an empty area of the canvas to select all tables
it touches, then drag any selected table to move the group. Click an empty area
to clear the selection. Press **Delete** to remove selected tables and their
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
**Select lookup tables** replaces the selection with tables connected to exactly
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
referenced table must have exactly one primary-key column. A matching non-primary
column in the second table is reused if its type matches; otherwise, the key
name and type are used to create a column. If the matching column is itself a
primary key, a separate `<table>_<key>` column is created, with a numeric suffix
if needed. Click the same table twice for a self-reference. Press Escape or
switch tools to cancel a pending link. The existing relationship controls remain
available for connecting existing columns.

Use **Save** or **Save as** to store a diagram as JSON, and **Open** to restore
it later. Opening another diagram replaces the current one, so save your work
first. On startup, the editor reopens the most recently opened or saved diagram.
Only saved changes are restored. If that file is unavailable, the editor starts
with an empty diagram and reports the error. The application remembers its
window size and position between launches; the first launch uses 1280 x 800.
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
reopened with **>**. Each import creates an expandable tree containing
**Logical model** and **Physical model**, with table rows and colored table icons.
Click a table to select its matching name in the open design and show its columns
in the right-hand pane. Tables without a matching design table are disabled.
These independent snapshots are saved inside the diagram file. Browsing does not
edit or switch the canvas, and subsequent canvas edits do not synchronize into
the snapshots.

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

Logical snapshots use the reviewed import definitions. Database physical
snapshots retain native column types, including SQL Server lengths, precision
and scale. CSV/JSON physical snapshots initially duplicate the inferred logical
definitions. Each physical model has a saved **DBMS** selector (SQLite or SQL
Server), automatically populated for database imports. Older database snapshots
infer their DBMS from the saved source; other snapshots show **Not specified**
until one is chosen. Changing DBMS identifies the intended engine but does not
convert types, change the live connection, or generate DDL. Views, procedures,
indexes and other unsupported schema objects are not included yet.

Database imports also have an **Actual database** branch with a saved SQLite
file location or SQL Server connection reference. **Refresh / Connect**
explicitly reads the current schema in the background without modifying either
model or the canvas. No connection is made just by opening a diagram.
Live metadata is session-only and is never saved in the diagram.
SQL Server passwords and usernames remain in the credentials vault. For SQL
authentication, unlock the vault and retain a saved connection with the matching
name, host, port and database; Windows authentication uses the current user.
Only non-secret endpoint, authentication-mode and TLS settings are kept in the
diagram. A failed refresh reports the error and retains the last successful
schema, labeled as such.

For an existing model without a database source, select **Connect to
database...** under its name in Model explorer. Choose a SQLite file or an
unlocked, saved SQL Server connection, then save the diagram. Attaching a
source does not import tables or change the logical or physical snapshots;
expand **Actual database** and select **Refresh / Connect** to read its schema.

For SQL Server sources, right-click the server/database name under **Actual
database** and choose **Query**. Each query tab has its own SQL editor and
connection; press **Execute** or F5 to run the SQL and view results or errors.
The editor provides line numbers, SQL syntax coloring, scrolling and standard
text editing. Close a query using the X on its tab.
SQL runs with the connection's database permissions, including permission to
modify data or schema. SQL authentication requires the matching saved profile
and an unlocked vault, as for refresh.

Query text and results are session-only. Closing a query closes its connection,
which rolls back any open transaction; a query error also closes the connection,
and earlier statements may already have completed. Wait for running queries
before opening another diagram. The pane does not yet support cancellation,
SSMS `GO` separators, informational messages or affected-row counts. Displayed
results are limited to 10,000 rows, 100 result sets, 512 columns per result set
and 8 MiB of stored result content; individual cells are limited to 16 KiB.
The query still runs to completion when the display limit is reached.

Older diagrams without snapshots get logical/physical copies of their existing
canvas definitions on opening. Their original database location and native
types cannot be recovered automatically, so they have no Actual database branch.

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

## Import SQLite

Choose **Import > SQLite...** and select a SQLite database. Its schema and text
values are read without changing the database; no data rows are imported. Select the tables to
include and review or edit their names, columns, types, keys and nullability.
The layout and group-selection behavior are the same as other imports. Only
foreign keys whose source and target tables are selected are added.
For imports with more than 20 tables, column editors start collapsed; expand
**Edit columns** to review individual tables.

Declared SQLite column types are retained as custom types when they are not
logical types. Columns with no declared type use BINARY; generated columns are
included as ordinary columns. Primary-key columns are marked non-null in the
diagram even though SQLite permits nulls in some primary keys. Foreign keys
are imported as individual column links, including each part of a composite
foreign key; the diagram does not group those links into a single constraint.
Views, SQLite internal and virtual-table shadow tables, hidden virtual-table
columns, indexes, defaults, checks, triggers, and referential actions are not
imported. An unresolvable foreign key is reported rather than silently omitted.

For columns declared TEXT, the review suggests the longest observed text value
in Unicode characters, including whitespace. Empty strings, nulls and non-text
values do not contribute; columns without non-empty text have no suggested
length. The suggestion is not a SQLite constraint and can be edited or cleared.
Custom declared types such as `VARCHAR(50)` remain unchanged. Reading all text
values may take time for large databases.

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
column links; SQL Server defaults, indexes and other constraints are not imported.
Only metadata visible to the login is shown, so sufficient metadata permissions
are required. Data rows are not imported.

To remember connections, enter a connection name and choose **Save connection**
in the connection window. Create or unlock the credentials vault there; a save
requested while it is locked completes after the vault is opened. You can also
manage the vault under **File > Settings > Security / Credentials**. Choose a
saved profile from **Saved connections** to restore its connection details and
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

## Code structure

- `src\diagram.rs` contains the current diagram model, validation, and linking
  behavior. It does not depend on the UI.
- `src\storage.rs` handles diagram JSON and the last-opened-file setting.
- `src\models.rs` defines imported schema snapshots and credential-free
  database references. `src\editor\explorer.rs` displays them and handles
  explicitly requested live schema refreshes.
- `src\import\csv.rs` infers a reviewable table structure from CSV records.
  `json.rs` infers JSON files and embedded JSON structure; `sqlite.rs` reads
  SQLite schemas, and `plan.rs` constructs related tables and foreign keys
  before the diagram is changed.
- `src\editor\mod.rs` owns editor state, tool selection, and the application
  shell. `canvas.rs`, `inspector.rs`, and `persistence.rs` handle canvas
  interaction, table editing, and file-dialog workflows respectively.
- Tests are grouped by model and editor behavior alongside these modules.

The canvas still represents one logical design, including legacy or custom
type strings. Explorer logical/physical snapshots are independent of it.
Physical-model editing, target-engine type mappings, synchronization, DDL
generation and full design validation have not yet been added.
