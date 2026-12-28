# Project guidelines

These rules apply throughout the repository, including the Rust engine, web
player, tooling, tests, and documentation.

## Language and naming

- Write all project content in English, including identifiers, comments,
  documentation, test descriptions, diagnostics, and commit messages.
- Give variables, functions, types, classes, files, and directories descriptive
  names that explain their purpose in the domain. Use verbs for actions and
  nouns for values and types. Include units when they affect interpretation.
- Follow the naming conventions of the language and the surrounding module.
  Preserve names required by external APIs, file formats, and table scripts.

## Structure and maintainability

- Follow established engineering practices and the project's formatting,
  linting, and testing conventions. Keep changes focused and reviewable.
- Keep files cohesive and reasonably sized. Split unrelated responsibilities
  into focused modules with clear interfaces. Group related files by feature
  or subsystem so their location is predictable.
- Keep control flow easy to trace. Prefer small functions, explicit dependencies,
  clear ownership, and early returns over deep nesting or hidden side effects.
- Explain non-obvious constraints and compatibility decisions where they matter.
  Add regression tests for fixes and verify the affected targets.

## Scalability and reuse

- Reuse existing components and extract shared behavior when multiple callers
  need it. Keep platform and hardware details behind narrow interfaces.
- Design changes so new tables, boards, and platforms can be added without
  duplicating logic or spreading special cases across the engine.
- Keep abstractions proportional to actual needs. Measure performance-sensitive
  changes with representative workloads and check resource use as those
  workloads grow.
