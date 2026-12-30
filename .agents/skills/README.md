# TraderLog project skills

Load the matching skill(s) **before** building or editing. Format: `<name>/SKILL.md` with YAML
frontmatter (`name`, `description`).

| Skill | Load when |
| :--- | :--- |
| `software-architecture-playbook` | Starting any new project or major feature; choosing stack; planning modules, demo data, verification. |
| `rust-build-and-verify` | Writing/changing any Rust code; cargo check/test/build/clippy; Windows cross-build; tests; error style. |
| `egui-desktop-ui` | Touching the UI layer — app shell, theme, painted cards/charts/tables, scrolling, editing buffers, egui 0.38 API traps. |
| `local-first-sqlite-backend` | Storage, schema, migrations, rusqlite, upserts/transactions, pure metrics, MT5/CSV ingestion, export. |
| `traderlog-project-playbook` | Any change in this repo — module map, metric conventions, state flow, "where to add a page/chart/metric/ingest", traps already hit. |
| `unslop-ui-quality` | Before calling ANY UI/feature finished, and whenever reviewing, screenshotting or polishing screens — "it compiles" is not done. Run it, look at it, fix slop. |

These are project-local playbooks. Keep general skills generic (no machine paths or repo names in
`rust-build-and-verify`, `egui-desktop-ui`, `local-first-sqlite-backend`,
`software-architecture-playbook`); repo specifics go in `traderlog-project-playbook` and
`AGENTS.md`. Update the playbook when the architecture changes.
