# Compiler

## Purpose

Guest-language parsing, normalization, typed IR, lowering, and target encoding.

## Ownership

This boundary is owned by `repository:malbolge`.

## Prohibitions

It must not collapse frontend, portable IR, lowering, or runtime ownership.

## Navigation

- [`c-frontend/`](c-frontend/): governed function `c-frontend`.
- [`typed-ir/`](typed-ir/): governed portable IR implementation.
- [`ternary-lowering/`](ternary-lowering/): governed pre-layout target lowering.
- [`frontend-json-adapter/`](frontend-json-adapter/): normalized frontend
  JSON admission and source-verified typed lowering.
- [`typed-cfg-adapter/`](typed-cfg-adapter/): validated symbolic CFG and
  guest state planning.
