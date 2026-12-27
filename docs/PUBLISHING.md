# Publishing

Track source, lockfiles, documentation, screenshots and automation in Git. Attach reviewed installers, standalone executables and checksums to the release.

## Source preflight

1. Inspect staged paths with **git diff --cached --name-only**. Confirm account files, credentials, logs, generated files and signing material are absent.
2. Run the [checks](TESTING.md) and verify relative documentation and image links.
3. Create the repository under the intended GitHub account. Check the repository name, owner and visibility before adding a remote and publishing.

## Packaging

~~~powershell
npm ci
npm run tauri -- build --bundles nsis
~~~

Keep the version aligned in **package.json**, **package-lock.json**, **src-tauri/Cargo.toml**, **src-tauri/Cargo.lock** and **src-tauri/tauri.conf.json**. Use **v1.0.0** as the first release tag. A regular build produces a local unsigned package under **src-tauri/target/release/bundle/nsis**.

## Signing

Use a code-signing certificate or approved signing service. Keep keys and signing configuration outside Git. Tauri supports a local Windows signing overlay. Use SHA-256 and a trusted RFC 3161 timestamp provider. Verify the embedded executable, standalone executable and installer independently.

The local signing build uses a self-signed certificate. Use a publicly trusted publisher certificate for distribution where Windows must validate the publisher on a default installation. A timestamp establishes the time of signing and does not confer publisher trust.

- [Tauri configuration reference](https://v2.tauri.app/reference/config/)
- [Microsoft SignTool documentation](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)
- [GitHub Releases documentation](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)

Attach the installer, optional standalone executable, SHA-256 sums and notices. Keep the bundled font notice with release assets. The font remains subject to its separate license. Keep archived development packages local.
