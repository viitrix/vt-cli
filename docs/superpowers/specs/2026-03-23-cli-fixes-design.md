# CLI Implementation Fixes Design

**Date:** 2026-03-23
**Status:** Approved

## Overview

This document defines the implementation plan for addressing completeness and best practice issues identified in the vt-cli codebase review.

## CRITICAL Fixes

### 1.1 MD5 Password Hashing - Add Security Warning

**Files:** `cli/auth.rs`, `README.md`

**Changes:**
- Keep MD5 hashing as-is (backend API requirement)
- Add prominent "Security Considerations" section in README.md
- Print warning to stderr when user runs `vt auth login`
- Add comment in `cli/auth.rs` explaining the backend requirement

### 1.2 Complete Version Download Implementation

**File:** `api/version.rs:121-128`

**Changes:**
- Replace placeholder with actual download logic
- Use `tokio::fs::write` for async file writing
- Handle missing download URL with proper error
- Propagate HTTP errors appropriately

### 1.3 Complete SDK JobHandle for Evaluation/Tuning

**File:** `sdk/mod.rs:475-482`

**Changes:**
- Add API methods for checking evaluation/tuning status
- Implement proper status polling in `JobHandle::status()`
- Implement proper progress tracking in `JobHandle::progress()`
- Replace hardcoded `JobStatus::Pending` with actual status

### 1.4 Fix URL Construction in build_url

**File:** `api/client.rs:42`

**Changes:**
- Normalize base URL by stripping trailing `/api/v1` if present
- Ensure consistent URL format: `{base}/api/v1{path}`
- Handle edge cases like trailing slashes

## HIGH Fixes

### 2.1 Remove color-eyre, Use miette Only

**Files:** `Cargo.toml`, `main.rs`, `error.rs`

**Changes:**
- Remove `color-eyre = "0.6"` dependency
- Update `main.rs` to use miette's panic hook
- Change return type handling to use `IntoDiagnostic`
- Ensure all error types work with miette

### 2.2 Add HTTP Client Timeouts

**File:** `api/client.rs`

**Configuration:**
- Connect timeout: 10 seconds
- Request timeout: 60 seconds
- Read timeout: 300 seconds (5 min for large uploads/downloads)

### 2.3 Add Token Storage Warning

**File:** `cli/auth.rs`

**Changes:**
- Print warning when saving token to config file
- Suggest using `VT_TOKEN` environment variable for sensitive environments

### 2.4 Remove Unused Parameters

**Files:** `cli/dataset.rs:73`, `cli/mod.rs:35-36`

**Changes:**
- Remove unused `--name` parameter from dataset upload command
- Remove unused global `--format` option
- Update README.md to remove documentation of these features

### 2.5 Add Test Coverage

**New test files:**
- `tests/client_test.rs` - URL building, timeout config
- `tests/error_test.rs` - error codes
- `tests/version_test.rs` - download functionality
- Integration tests using `mockito`

**Target:** ~60-70% coverage on critical paths

## MEDIUM Fixes

### 3.1 Add Input Validation for Thresholds

**File:** `cli/infer.rs`

**Changes:**
- Add `validate_threshold()` helper function
- Validate `conf_threshold` and `iou_threshold` are in range [0.0, 1.0]
- Return descriptive error for invalid values

### 3.2 Add Retry Logic for Transient Failures

**File:** `api/client.rs`, `Cargo.toml`

**Changes:**
- Add `reqwest-retry` dependency
- Configure exponential backoff retry policy
- Retry on 5xx errors and network failures
- Max 3 retries with bounds between 1-3 seconds

### 3.3 Use Async File Operations

**Files:** `cli/eval.rs`, `api/client.rs`

**Changes:**
- Replace `std::fs::write` with `tokio::fs::write`
- Replace `std::fs::read` with `tokio::fs::read`
- Replace `std::fs::File` with `tokio::fs::File`

### 3.4 Extract Common Helper Functions

**File:** New `api/utils.rs`

**Changes:**
- Create shared module for common helpers
- Move `default_page()` and `default_page_size()` functions
- Update imports in `model.rs`, `dataset.rs`, `version.rs`, `train.rs`

### 3.5 Fix Silent Parse Failures

**File:** `cli/stream.rs:78`

**Changes:**
- Replace `unwrap_or(0)` with proper error handling
- Return `Error::InvalidInput` for invalid device IDs

### 3.6 Fix Unreachable Match Arms

**File:** `cli/model.rs:189,213`

**Changes:**
- Remove dead `_ => Ok(())` catch-all match arms
- Ensure all cases are explicitly handled

## Summary

| Priority | Count | Key Changes |
|----------|-------|-------------|
| CRITICAL | 4 | Version download, SDK completion, URL fix, MD5 warning |
| HIGH | 5 | Error library consolidation, timeouts, token warning, unused params, tests |
| MEDIUM | 6 | Validation, retry logic, async I/O, helpers, parse errors, dead code |

## Dependencies to Add

```toml
reqwest-retry = "0.7"
```

## Dependencies to Remove

```toml
color-eyre = "0.6"
```
