# Security policy

## Reporting a vulnerability

Please report security problems **privately**. Do not open a public issue.

Use GitHub Security Advisories: go to the
[Security tab of the repository](https://github.com/caianmeirelescm/claude-doppel/security/advisories/new) and choose
**Report a vulnerability**. Include what you found, how to reproduce it, the operating system and Doppel versions, and what you
think the impact is.

You can expect an acknowledgement within a few days. This is a volunteer project, so fixes are made on a best-effort
basis. Please give a reasonable time to fix a problem before you disclose it.

## What is in scope

Doppel for Claude handles things that matter on a user's machine. Reports about these areas are especially useful:

- **Code signing.** How instances are signed, the "Doppel Local Signing" certificate (how it is generated, stored,
  trusted and used), the entitlements applied to copies, and anything that could make Doppel sign something it should
  not, or leak or export key material.
- **Keychain.** Any read of Keychain items other than listing signing identities and the public certificate of
  "Doppel Local Signing", any way to make the key usable by another program, and the one-time password handling
  during the certificate import.
- **File deletion and replacement paths.** Anything that could delete, move or overwrite files outside the app and
  data folder of an instance: deleting an instance, the atomic swap of a rebuilt app, trashing, the
  `~/.local/bin/doppel` link, the shortcuts and the user `PATH` on Windows, and path handling of names, slugs and `--apps-dir` / `--data-root`.
- **The launcher.** What it executes, and how it decides which data folder to use.
- **Sign-in links (Windows).** Validation of a pasted `claude://` link, and anything that logs or stores it.
- **The release pipeline.** The build and release workflow and the files it publishes.

## Out of scope

- Vulnerabilities in the Claude Desktop app itself or in Anthropic's services. Report those to Anthropic.
- Problems that need an attacker who can already run code as the user or modify `/Applications` or the
  folders of the user.
- The fact that releases are not notarized (macOS) or signed (Windows) yet (this is known and documented).
- A copy of Claude re-signed with a local certificate is, by design, not signed by Anthropic.

## Supported versions

Only the latest release receives fixes.
