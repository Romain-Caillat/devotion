# Server

How the running pieces keep the rules true.

<!-- index:start -->
| Sheet | Resolves | State |
|---|---|---|
| [Backend layers](layering.md) | One place per business rule | settled · 2026-09-10 |
| [Block storage](block-storage.md) | Everything is a block | settled · 2026-09-10 |
| [Computed columns](computed-columns.md) | Figures count only what the reader sees | settled · 2026-09-25 |
| [Depth and volume caps](safety-caps.md) | Limits stop a bug, they are not tuning | settled · 2026-09-10 |
| [Error codes](error-codes.md) | Every word on screen is translated | settled · 2026-09-10 |
| [Live page body](live-page-body.md) | No edit is lost in silence | settled · 2026-09-26 |
| [Locked read-modify-write](locked-read-modify-write.md) | One place per business rule, A write keeps what it does not own | settled · 2026-09-10 |
| [Re-targeting is destroy and recreate](re-targeting.md) | Everything is a block | settled · 2026-09-10 |
| [SQL first, memory second](single-write-source.md) | A write keeps what it does not own | settled · 2026-09-10 |
| [Semantic index lock order](semantic-index.md) | Everything is a block | settled · 2026-09-25 |
| [Strip-then-merge on JSONB properties](strip-then-merge.md) | A write keeps what it does not own | settled · 2026-09-10 |
| [Text search and case](text-search.md) | - | settled · 2026-09-10 |
| [Two write paths check every shape](generic-patch.md) | One place per business rule | settled · 2026-09-10 |
<!-- index:end -->
