# Computed columns (Formula, Rollup, footer totals)

`databases/compute-columns`. Reference for how calculated columns work
and why they are built this way.

## Evaluator choice: Rhai

The ticket asked for an existing library rather than a home-grown
parser. Chosen: **Rhai 1.24** — license `MIT OR Apache-2.0` (read from
the crate manifest), pure Rust, evaluated in-process on the server,
regular releases.

Other Rust evaluators considered (evalexpr, fasteval, cel-interpreter)
were **not re-checked here**: the build is offline and their license and
maintenance status were not verified against their current manifests.
Re-check them before revisiting the choice.

Rhai is GPL-v3 compatible, evaluates in the backend (so computed
values stay filterable and sortable server-side), and provides the
expression grammar (arithmetic, comparisons, `if … else`, text and
number built-ins). What Devotion owns on top is only what is specific to
its data model: `prop("Column")` references, dependency order, the
refusal of self and circular references, and the rollup walk.

### Sandbox

Formulas are untrusted input evaluated on the server
(`services/compute_service.rs::build_engine`):

- expression-only mode (`compile_expression`): no statements, no
  loops, no `eval`, no modules;
- no functions or closures at all (`no_function` feature): a closure
  passed to a native `map` / `reduce` escapes the operation counter, so
  nested ones could multiply work per row;
- caps on operations (20 000), expression depth, string, array and map
  sizes; the native text functions (`replace_all`, `join`) check their
  output size before allocating;
- `print` / `debug` are no-ops; unknown variables fail at compile time.

Every column number enters a formula as a float, so `5 / 2` is `2.5`,
never Rhai's integer division.

## Values are computed on read, never stored

- A formula may use `today()` / `now()`: a stored value would go stale
  with no write to trigger a recompute.
- A rollup aggregates entries of another database and must only count
  what **the reader** may see (users through their tuples, guests
  through their share scope). A stored number would be the same for
  everyone and leak the rest.

So every read path that returns entries computes them for the caller:
the `collectionEntries` and `block` GraphQL queries, and the REST
responses for `GET/PATCH /api/blocks/{id}`, entry creation and value
edits. A computed value is written into the response's
`properties.values`, never into the database; writing one is refused
("this column is calculated and cannot be edited").

A failed computation is returned as `{"error": "…"}` in place of the
value. The UI shows "Error" with the reason; filters, sorts and totals
treat it as empty.

## Formulas

Reference a column with `prop("Name")` (case-insensitive). Only literal
names count as dependencies: `prop("A" + x)` fails at evaluation, which
keeps cycle detection sound.

Refused when the column is created or edited: syntax errors, a
reference to a missing column, to itself, or a chain that comes back to
itself. On disk, a cycle that slipped in anyway (hand-edited schema)
renders as an error cell, never a hang.

Functions beyond Rhai's operators:

| Family | Functions |
|---|---|
| Conditions | `if c { a } else { b }`, `if_else(c, a, b)`, `empty(x)` |
| Numbers | `round(x)`, `round(x, digits)`, `floor`, `ceil`, `abs`, `min(a, b)`, `max(a, b)`, `number(x)` |
| Text | `+` concatenates, `text(x)`, `upper`, `lower`, `trim`, `length`, `contains(x, part)`, `replace_all(x, from, to)`, `join(list, sep)` |
| Dates | `today()`, `now()`, `date("2026-01-31")`, `date_add(d, n, unit)`, `date_subtract(d, n, unit)`, `date_between(a, b, unit)` (= a − b, truncated), `year`, `month`, `day`, `weekday` (1 = Monday), `format_date(d, "%d/%m/%Y")`; `d1 - d2` gives days; dates compare with `< > ==` |

Units: `minutes`, `hours`, `days`, `weeks`, `months`, `years`.

Examples:

- line total: `prop("Price") * prop("Quantity")`
- days left: `date_between(prop("Due"), today(), "days")`
- open flag: `if prop("Done") { 0 } else { 1 }`

## Rollups

Relations are single-valued and point one way, so a rollup reads the
**back-reference**: the entries of a source database whose relation
column points at the entry being displayed ("the tasks whose Project is
this project"). Definition: source database, its relation column
(which must target this database), the column to read, the function.

Functions: count all, count values, count empty, count checked, count
unchecked, sum, average, min, max. Sums and averages use exact decimals.

A rollup reads a stored column or a formula of the source that itself
reads no rollup. So there is no rollup-of-rollup and no cross-database
recursion: evaluation order is local formulas → rollups → the remaining
formulas.

Access:
- defining a rollup requires read access on the source database; an
  unreadable source answers 404, exactly like a missing one;
- at read time each linked entry is kept only if the caller may read
  it; a source the caller cannot read yields the same value as "no
  linked entries" (0 for a count), and configuration errors only show
  once the caller can see a linked entry.

## Footer totals

Each column may carry a `total` (same functions as rollups), saved on
the column itself, so every Table view of the database shows it. The
server computes it over the rows the view's filters keep
(`collectionTotals` GraphQL query), with exact decimals.

## Live updates

A cell edit returns the recomputed entry. Views and the entry header
also refetch on realtime events coming from the databases their
rollups read, so a task ticked in another tab updates the project's
count.

## Renaming and deleting columns

No endpoint renames or deletes a column today. If one appears, the
current behavior is: a formula or rollup pointing at a missing column
shows an error cell naming it; nothing is rewritten. Whether a rename
should rewrite the formulas that use the column (and whether a delete
should be refused while a formula uses it) is an open product question.

## API

- `POST /api/blocks/{collectionId}/properties` accepts `formula`
  (Formula only) and `rollup` (Rollup only):
  `{ "sourceCollectionId", "relationProperty", "targetProperty"?, "function" }`.
- `PATCH /api/blocks/{collectionId}/property-calculation`:
  `{ "name", "formula"?, "rollup"?, "total"? }` — `total: null` removes
  the total.
- GraphQL `collectionTotals(collectionId, filters)` and
  `incomingRelations(collectionId)` (databases whose relation points
  here, filtered by read access).
