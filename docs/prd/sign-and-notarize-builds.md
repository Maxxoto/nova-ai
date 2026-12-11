---
feature: sign-and-notarize-builds
branch: feat/sign-and-notarize-builds
base: stage
rfc: docs/rfc/RFC-0002-platform-shell.md
surface: shell
order: 20
depends: []
---

# Sign and notarize the macOS build

- **Owner:** Maxxoto
- **Status:** Blocked — needs a paid Apple Developer ID and notary credentials
- **Refs:** `shell/src-tauri/tauri.conf.json` (no `signingIdentity`) ·
  `shell/README.md` "Package (unsigned .dmg)" · README "Known gaps"

## 1. Problem

`shell/src-tauri/tauri.conf.json` declares `bundle.macOS` with `minimumSystemVersion` and
`infoPlist` only — there is no `signingIdentity` and no hardened runtime, and
`shell/README.md` documents the output as an **unsigned** `.dmg`:

```
cd shell/src-tauri && npx --yes @tauri-apps/cli@2 build
# → target/release/bundle/dmg/Ruoxi_0.1.0_aarch64.dmg
```

**Cost:** every user who installs the DMG meets a Gatekeeper warning and a Keychain prompt
on first start, which is the exact moment a privacy-first app must not look suspicious.

## 2. Solution

Sign the app with a Developer ID Application certificate and notarize the DMG with
`notarytool`, driven by environment variables so no credential enters the repository.

| Rejected | Reason |
| --- | --- |
| Ad-hoc signing (`codesign -s -`) | Removes nothing; Gatekeeper still quarantines the download |
| Distributing outside the DMG | Sidesteps the warning by removing the installer, not the cause |

## 3. Requirements

Every requirement is blocked until the owner supplies an Apple Developer Program
membership and a Developer ID Application certificate.

- [ ] R1 — When the packaging step runs with signing credentials in the environment, the
  produced `.app` shall carry a valid Developer ID signature. (blocked: needs a paid Apple
  Developer ID certificate and its team id)
- [ ] R2 — When the DMG is notarized, `spctl --assess` shall accept it. (blocked: needs
  `notarytool` credentials — Apple ID, team id, app-specific password)
- [ ] R3 — When a credential is absent, the packaging step shall fail loudly instead of
  producing an unsigned artifact. (blocked: follows R1)

### Baseline gate

`bash ~/.orca/automations/nova-ai-loop/gate.sh` must print `GATE: PASS` before any box above is ticked.

## 4. Out of scope

- Windows code signing.
- Mac App Store distribution.

## 5. History

- 2026-12-08 — PRD written from the unsigned packaging section and the missing
  `signingIdentity`; all requirements blocked on owner-supplied credentials.
