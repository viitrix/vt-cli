# Changelog

## Unreleased

### Changed (Batch 4)
- `--wait` on `train/eval/tune start` retries transient fetch errors until
  the timeout deadline instead of aborting; the last fetch error is returned
  when the deadline expires (bare `--wait` retries forever).
- Completion env var renamed `COMPLETE` → `VT_CLI_COMPLETE` (scripts that
  exported the old var must update).
- Config writes are file-scoped: `auth login`, `auth logout`, `auth api-key
  use`, and `config set` edit only the affected keys in `config.yaml` and the
  env-merged settings are never serialized, so environment-provided
  credentials (`VT_TOKEN`, `VT_API_KEY`) cannot leak into the plaintext
  config file.
- Backend "not found" responses now exit **5** (previously 4, network class).
- `auth api-key validate` now validates environment-provided credentials
  (`VT_API_KEY`) instead of reporting no key configured.

### Breaking changes (Batch 3)
- `dataset update/export/auto-label/stop-auto-label` take the dataset ID as a
  positional argument instead of `--dataset-id`.
- `dataset version release <dataset_id> <version_id>` replaces
  `dataset release-version --dataset-id … --version-id …` (the old form is
  hidden but still works).

### Added (Batch 3)
- `--wait [<SECONDS>]` on `train start`, `eval start`, `tune start` (bare
  `--wait` waits forever) and `--watch` on `train status` to poll until Ctrl-C.
- `auth status` shows the configured server, the auth method in use, and the
  current user.
- `config get|set|list|path`: inspect and edit the config file from the CLI
  (whitelist `server`, `inference-server`, `inference-api-key`, `cache-dir`,
  `output`; credentials stay with `auth login` / `auth api-key use`).
- `vt-cli manpage` prints the roff man page for the whole CLI.
- Dynamic shell completion: `completions --shell bash|zsh|fish|powershell`
  emits registration scripts that re-invoke the binary (clap_complete's
  `COMPLETE` env protocol, cursor index in `_CLAP_COMPLETE_INDEX`), so Tab
  completes commands, flags, and resource IDs fetched from the server with a
  2-second silent-degrade timeout.
- JSON output on the previously table-only lists: `workflow list-blocks`,
  `video memory`, `train gpu`, `model server-list`, and the model niche
  sublists (`data-expansions`, `deploy-modes`, `versions`, `model-labels`,
  `training-curve`, `training-errors`, `training-info`, `reviews`).

### Breaking changes (Batch 2)
- `dataset create/upload`: `--label-type`/`--scene` now take names
  (`detection|classification|segmentation`, `indoor|outdoor|other`) instead of
  numeric codes (0/1/2).
- Per-command output flags removed: `dataset list -o/--output`,
  `stream list --output`, `infer model list --output`, `model list --json`.
  Use the global `--output table|json` (or `VT_OUTPUT_FORMAT` / config
  `output.format`) instead.
- `stream list` JSON keys renamed (`stream_id`→`id`, `model_id`→`model`);
  `fps` JSON type changed number→string (missing fps serializes as `"-"`),
  and a missing `model_id` serializes as `"-"` instead of null.
- `infer model list` JSON now uses the row schema
  `{id, model_type, status, labels[]}` (labels stay a full array; the table
  shows a count).

### Added
- Global `--output table|json` on every list command; JSON is stable,
  machine-readable stdout.
- Exit codes: 0 ok, 1 general, 2 usage, 3 auth, 4 network, 5 not found,
  6 non-interactive safety refusal, 7 inference server.

### Earlier (Batch 1)
- `dataset version get|delete`; delete confirmation with `--yes` on all
  destructive commands (non-interactive sessions refuse without it).
- `vt-cli completions --shell bash|zsh|fish|powershell`.
