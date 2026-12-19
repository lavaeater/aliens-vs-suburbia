# Repository Guidelines

## Project Structure & Module Organization

This is a Rust 2024 Bevy game. The main game lives in `src/`, organized by feature (for example `src/player/`, `src/map/`, and `src/ui/`). Unit tests usually sit beside the code in `#[cfg(test)]` modules. Integration and headless playtest scenarios live in `tests/`. Runtime assets—including maps, definitions, models, audio, and shaders—are under `assets/`. Local workspace crates include `turbofacts/` and `bevy_mod_inverse_kinematics/`; `vendor/` contains patched dependencies.

## Build, Test, and Development Commands

- `cargo run` builds and launches the game; use `cargo run --release` for an optimized build.
- `cargo check` checks the workspace without producing a runnable binary.
- `cargo test` runs the regular workspace tests.
- `cargo fmt --all` formats Rust code; `cargo clippy --workspace` runs lint checks.
- `cargo run --features map-editor -- --map-editor` launches the map editor.
- Headless playtest scenarios are opt-in: `cargo test --features playtest --test playtest -- --ignored --test-threads=1`.

## Coding Style & Naming Conventions

Use standard Rust formatting (four-space indentation, applied by `rustfmt`). Follow Rust naming conventions: `snake_case` for modules, functions, and variables; `UpperCamelCase` for types and traits; and `SCREAMING_SNAKE_CASE` for constants. Keep gameplay code in its feature module and keep asset/config formats consistent with neighboring files (`.ron`, `.map`, or shader files). Workspace Clippy rules are defined in the root `Cargo.toml`; several panic-prone operations such as `unwrap` and `expect` are denied.

## Testing Guidelines

Add focused unit tests beside the implementation and integration tests under `tests/`. Run `cargo test` for normal changes. The bot-driven playtests are ignored by default and require the explicit command above; scenario inputs are stored under `tests/playtest/` and reports are written under `target/playtest/`.

## Commit & Pull Request Guidelines

Recent commits use short, descriptive subjects, often naming the feature (for example, `Story engine (#58)` or `Style tuning (#57)`). Keep subjects concise and action-oriented. Pull requests should explain the gameplay or code change, note relevant validation commands, link related issues when available, and include screenshots or playtest observations for visible changes.

## Configuration and Assets

Do not commit credentials or local machine settings. Preserve attribution when adding or replacing third-party art or audio; asset attribution files are kept alongside the relevant collections or in `assets/attributions.txt`.
