# Project Instructions for AI Agents

## Alpha stage — breaking changes are allowed (and expected)

**canvat is in the alpha stage.** Its public API is unstable and backward compatibility is **not** a requirement.

- Prefer the cleanest, most coherent API over preserving old names, signatures, types, module paths, or behavior.
- You may freely rename, remove, reshape, or re-layer public items when doing so improves the framework.
- Do **not** add compatibility shims, deprecated aliases, legacy wrappers, or migration glue unless the user explicitly asks for them.
- When a public API changes, update all in-repo callers (`src/`, `examples/`, tests, doctests, `README.md`) in the same change.
- Treat previous public surface as disposable design material, not a contract.

## Release / publishing workflow

- Building release builds locally is allowed without asking (for example
  `cargo build --release`, release tests, local benchmarking, and package
  dry-runs/checks).
- **Publishing a release requires explicit user confirmation every time.**
  Do **not** create or push release tags, run `gh release create` / GitHub
  release publishing, or run `cargo publish` unless the user explicitly
  confirms it in the current request.
- When changes are ready for release, finish local verification and then ask
  the user to confirm before tagging, pushing release tags, or publishing.

## Project layout and design constraints

- `src/` is the `canvat` framework library. Files under `examples/` (`bloomberg.rs`, `bilingual.rs`, ...) are demo applications (CANVAT PRO, bilingual typesetting demo), not part of the library; keep framework concerns in `src/`.
- Core stays lightweight and grid-first: all positions/sizes are in character cells; there are no pixel coordinates in the core.
- Core has zero third-party dependencies. `term` (crossterm), `window` (windows-sys + windows/Direct2D/DirectWrite), and `image` are optional features.
- Grid rules live on cell boundaries (between cells, never occupying a cell). Vector layers are real vector paths rendered natively by Direct2D, not glyph approximations.
- The native window backend uses Direct2D + DirectWrite (no GDI drawing) and is DPI-aware with whole-cell sizing.
- Update `README.md`, rustdoc, tests, and screenshots when behavior or public APIs change. Prefer verifying GUI changes by running the demo and checking rendering/input, not only compiling.

See `README.md` for the full design overview and API documentation.
