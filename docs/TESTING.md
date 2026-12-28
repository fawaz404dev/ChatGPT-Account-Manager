# Testing

Run from the repository root on Windows with Node.js 24, Microsoft Edge, Rust stable and the MSVC build tools.

| Check | Command | Scope |
| --- | --- | --- |
| Production frontend build | **npm run build** | TypeScript, styles and asset bundling |
| Frontend unit tests | **npm test** | UI model behavior |
| Browser integration | **npm run e2e** | Production frontend against a synthetic native bridge |
| Native regression tests | **cargo test --locked --release --manifest-path src-tauri/Cargo.toml --bin chatgpt-account-manager** | Registry, paths, identity, switching, history and recovery |
| Rust lint | **cargo clippy --locked --release --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings** | Native code analysis |
| Screenshots | **npm run screenshots** | English LTR, Arabic RTL, light and dark workflows |

The browser tests cover registration, switching, quota errors, settings, account actions, navigation, narrow layouts and reduced motion. The reusable fixture in **tests/fixtures/manager-preview.ts** supplies synthetic account data and native event behavior. See the [screenshot gallery](screenshots/README.md).

## Optional Windows integration

Native ignored tests may require a compatible ChatGPT installation from Microsoft Store, an interactive session or local databases. Read the selected test in **src-tauri/src/tests.rs** or **src-tauri/src/library.rs** before running it.

The **real_desktop** test opens real ChatGPT windows for disposable profiles. It verifies A → B → A, recognition after reopening the manager state, and release of the profile locks before recycling the fixtures. The 1.0.3 compatibility check passed with Store build **26.1218.14179.0**.

~~~powershell
cargo test --locked --release --manifest-path src-tauri/Cargo.toml --bin chatgpt-account-manager real_desktop -- --ignored --nocapture
~~~

The **local_import** test expects **CAM_FIXTURE** to point to a Codex database fixture and also reads the default Codex home. Use a dedicated Windows test user or VM with synthetic Codex data. The destination is a temporary profile. Keep these local database fixtures and reports out of GitHub.
