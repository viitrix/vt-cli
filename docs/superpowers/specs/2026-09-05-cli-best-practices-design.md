# vt-cli Best Practices & Completeness Design

**Date:** 2026-09-05
**Status:** Approved (pending implementation plan)

## Overview

Close the functional-completeness gaps and industry-practice gaps identified in
the 2026-09-05 CLI review. Two user-named gaps anchor the work: shell
completions (none today) and dataset version deletion (backend contract exists,
CLI does not expose it). Nine sections cover the full P0–P2 scope, implemented
in three independent batches.

Verified against the backend contract:

- `protos/vt/service/v1/dataset.proto` already defines `GetVersion` and
  `DeleteVersion` (`dataset_id` + `version_id`); `service/api/connect/dataset_impl.py`
  implements both (`require_admin` only).
- `service/domain/dataset/dataset_service.py` `DatasetVersionService.delete`
  removes the version **and** its label-task data with no released-version
  guard — the CLI-side warning in §B is the only protection users get.

## Breaking changes (explicitly accepted)

1. **§D** — `--label-type` / `--scene` switch from magic numbers (0/1/2) to
   `ValueEnum` names. `--label-type 0` will be rejected.
2. **§I** — single-resource operations move `--dataset-id`-style flags to
   positional `<id>` arguments.

Both are CLI-local UX, not connect-rpc contract changes. Scripts using the old
forms must be updated; changes are called out in the CHANGELOG. If existing
scripts are identified before Batch 2 lands, add transitional aliases
(deprecated, hidden from help) instead of hard breakage.

## A. Shell completions (static + dynamic)

**Dependency:** `clap_complete = { version = "4.5", features = ["unstable-dynamic"] }`.

**Static:** new subcommand `vt-cli completions --shell bash|zsh|fish|powershell`
prints the registration script to stdout. README documents
`source <(vt-cli completions --shell bash)` and the zsh fpath install.

**Dynamic ID completion:** a `CompleteEnv` hook in `main()` intercepts
completion invocations before normal parsing. The completer decides candidates
by what the cursor is completing:

- Resource-ID arguments (dataset, model, device, version): call the backend
  list API with a **2-second timeout**; on failure or when unauthenticated,
  degrade silently to empty candidates. Completion must never hang.
- Model arguments reuse the existing resolver, so both names and IDs complete.
- Path arguments fall back to file completion.

## B. Dataset version get/delete

**API layer (`cli/src/api/dataset.rs`):** add `get_version(client, dataset_id,
version_id)` and `delete_version(client, dataset_id, version_id)` via
`unary_call` to `vt.service.v1.DatasetService` `GetVersion`/`DeleteVersion`.

**CLI (`cli/src/cli/dataset.rs`):**

- `vt-cli dataset version get <dataset_id> <version_id>` — prints name,
  release status (1=未发布, 2=待审核, 3=已发布, 4=已驳回), image/labeled counts,
  audit info.
- `vt-cli dataset version delete <dataset_id> <version_id>` — fetches the
  version first; if status = 3 (released) print a warning to stderr and require
  interactive confirmation (per user decision: warn-then-continue, no
  additional `--force`); `--yes` skips the prompt. Passes backend errors
  through unchanged.

**Deprecation:** existing top-level `dataset release-version` and
`dataset export --version-id` remain but are marked deprecated (hidden from
help); version-scoped operations live under `dataset version`, mirroring
`model get-version/delete-version`.

## C. Delete confirmation + `--yes`

**Scope:** `dataset delete`, `dataset version delete`, `model delete`,
`model delete-version`, `device delete`, `eval delete`, `tune delete`,
`stream delete`, `infer remove`, `labeling delete-label`,
`labeling clean-images`, `upload delete`, `auth admin delete-user`,
`auth admin delete-role`.

**Mechanism:** shared `confirm_destructive(target: &str, yes: bool) -> Result<()>`
in `crate::output`:

1. `--yes` → proceed immediately.
2. Interactive TTY → `dialoguer::Confirm` with default **No**.
3. Non-TTY without `--yes` → refuse with a clear error mapped to exit code 6
   (§F). This is what keeps CI safe.

Every destructive command gains `#[arg(short = 'y', long)] yes: bool`.
High-impact confirmations state the blast radius explicitly (e.g. deleting a
dataset also deletes every version and its label data).

## D. ValueEnum for enum-ish arguments

`dataset create` / `dataset upload`:

- `--label-type detection|classification|segmentation` (internal mapping to
  backend codes 1200/1100/1300 stays in `DatasetApi::create`).
- `--scene indoor|outdoor|other`.

Implemented with `clap::ValueEnum`; help text shows the names.

## E. Global output format

Wire up the currently dead `output::OutputFormat` (drop YAML — YAGNI):

- Global `--output table|json` (clap `global = true`), `VT_OUTPUT` env var, and
  the existing `output.format` config key; precedence flag > env > config.
- All `list`/`get` commands emit through one path. Machine-readable data goes
  to **stdout**; progress, headers, and logs go to **stderr** (existing
  convention, now enforced and e2e-tested).

## F. Exit-code taxonomy

`main()` maps errors to exit codes via a new `exit_code()` alongside the
existing `error_code()`:

| Code | Meaning |
|------|---------|
| 0 | success |
| 1 | general error |
| 2 | usage error (clap default) |
| 3 | authentication failure / not authenticated |
| 4 | network error (incl. ConnectRPC transport) |
| 5 | resource not found |
| 6 | non-interactive safety refusal (§C) |
| 7 | inference-server error |

miette diagnostics still print; the process exits with the mapped code.

## G. Long-job waiting

- `train start --wait [SECONDS]` — poll every 5 s (fixed interval, no tuning
  knob) until a terminal state (completed/failed). Optional value caps the
  wait; no value waits indefinitely (Ctrl-C aborts). Failure or timeout exits
  with code 1 and a clear message; success exits 0.
- `train status <id> --watch` — refresh the status line in place until Ctrl-C.
- `eval start --wait [SECONDS]`, `tune start --wait [SECONDS]` — same
  semantics.

## H. `auth status` + `config` subcommand

- `vt-cli auth status` — server URL, auth method (token vs api-key), current
  user via `get_current_user`, config file path.
- `vt-cli config get|set|list|path` — whitelisted keys only (`server`,
  `inference-server`, `inference-api-key`, `cache-dir`, `output`). `token` and
  `api-key` are **not** settable via `config set`; the error points at
  `auth login` / `auth api-key use` to avoid plaintext credential detours.

## I. Argument style + docs

- Convention: single-resource ops take positional IDs
  (`dataset delete <id>`, `dataset version get <dataset_id> <version_id>`);
  list filters take flags. Migrate `dataset update/export/release-version/
  auto-label/stop-auto-label` from `--dataset-id` flags to positional.
- README rewritten to match the real CLI; new sections for completions, exit
  codes, JSON output.
- New `vt-cli manpage` subcommand (clap_mangen) prints the roff man page.

## Batches (one PR each, independently mergeable)

| Batch | Contents | Est. files |
|-------|----------|------------|
| 1 (P0) | §B + §C + static part of §A | ~6 |
| 2 (P1) | §D + §E + §F | ~12 |
| 3 (P2) | dynamic §A + §G + §H + §I | ~15 |

## Testing

- **Unit:** `confirm_destructive` three modes (yes / TTY confirm / non-TTY
  refusal), exit-code mapping, ValueEnum parsing, dynamic completer (mockito
  fake backend), version get/delete serialization.
- **E2E:** extend `tests/e2e_cli_binary_test.rs` — completions output smoke,
  `--output json` stdout/stderr separation, non-TTY delete refusal, `--wait`
  against a stubbed job lifecycle.
- **Smoke:** run the built binary against a live dev backend for §B flows.
- CLI work is not browser-verifiable; verification is `cargo test` plus real
  binary smoke runs (stated limitation).
