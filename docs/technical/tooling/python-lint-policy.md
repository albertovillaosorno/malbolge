# Python lint policy by responsibility

## Decision

Ruff remains repository-wide, with a pinned version and all stable and
preview rules selected by default. Explicit path-scoped exceptions recognize
that executable verification and repository automation have different
responsibilities from product and research implementations.

No source directory is removed from the validation surface. Formatting,
undefined-name detection, unused local variables, and concrete security
checks remain active.

## Verification code

The root test tree and benchmark test trees admit literal expected values,
standard-library unittest assertions, and white-box observations. A literal
oracle is often clearer than a named constant used only once. A descriptive
test name can document the invariant without a repetitive docstring.
Framework callbacks may deliberately accept unused arguments.

These exceptions do not require authors to remove useful named constants,
doc strings or private-state boundaries. They admit both direct and structured
test expressions without enforcing one style at the expense of clarity.
Test modules may use framework-driven argument lists and instance methods
that do not read instance state, such as test doubles. The number of methods
in a unittest suite is not an application programming interface budget.
Lists and tuples are both valid parameter case containers.

Control-flow, statement, local-variable and nesting budgets remain active.
The signature and class-method exceptions apply only to test modules, not
shared test utilities or production classes.

Subprocess imports and ordinary non-shell calls are permitted in these test
scopes because they are intrinsic to verifying pinned compilers and tools.
Review must still establish executable identity, argument provenance,
explicit bounds, and appropriate cleanup. Shell execution, ambiguous
executable paths, and other applicable security checks remain subject to
lint. This exception does not establish subprocess safety.

## Repository automation

The enumerated automation and tooling scopes admit direct, descriptive
exception messages at the failure site. A typed exception need not require
a new exception class or temporary string variable solely for compliance.
This exception concerns message construction, not the choice of error type
or the preservation of causal evidence.

Subprocess call checks, magic-value checks, structural budgets, typing,
and other applicable rules remain enabled for automation.

## Validation and review

Policy changes must report findings removed by policy separately from
findings removed by source repairs. Do not use a directory-wide lint
exemption, a global security-rule ignore, or a blanket unsafe autofix to
make a count appear clean. Keep independent negative and positive tests.

The configuration is the machine-readable authority. This document explains
its scoped exceptions and must be updated when their semantics change.
