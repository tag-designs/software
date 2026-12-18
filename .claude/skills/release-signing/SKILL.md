---
name: release-signing
description: Sign, notarize and finish a host tools release (vX.Y). Bring CI's ad-hoc macOS DMG to the Developer ID key on this Mac with sign-latest (attestation check, re-sign, notarize, staple, verify, upload to the draft), and, once a Public Trust profile exists, Authenticode-sign the Windows ZIP with sign-latest-windows. Use when cutting or repairing a host tools release.
---

# Sign a host tools release

The procedures are "Releasing the host tools" in
`docs/release/release-procedure.md` (macOS) and
`docs/release/windows-code-signing.md` (Windows). Decisions 0024 and 0025 in
`docs/decisions/` say why signing happens on this Mac and not in CI. Firmware
releases (`fw-v*`) are not signed; see the `firmware-release` skill.

## Rules

- **Pushing a `vX.Y` tag starts a release.** It is the user's decision: ask
  first. Push the commits before the tag (`git branch -r --contains HEAD`).
  Release from a commit where the new tag is the highest `vX.Y`.
- **Never move or delete a pushed tag.** After a failure, fix the problem and
  release under the next number. An unpublished draft costs nothing.
- **The scripts never change a published release.** Publishing the draft is
  the user's step, after the download test.
- Keys and credentials stay on this Mac: the Developer ID identity, the
  `tag-notary` keychain profile, and the Azure sign-in. Never print, copy or
  commit them.

## macOS (every release)

Once per Mac, the notary profile:
`xcrun notarytool store-credentials tag-notary --apple-id <apple-id> --team-id <team>`
(the procedure gives the team ID). It prompts for the password itself; do not
pass it on the command line.

1. Tag and push: `git tag -a vX.Y -m "Host tools vX.Y"`, then
   `git push origin refs/tags/vX.Y`, then `gh run watch`.
2. Check the draft with `gh release view vX.Y`. It should have one asset, the
   Windows `.zip`, and no `.dmg`.
3. Sign, notarize and upload, from any configured macOS build tree:

   ```sh
   cmake --build <build-dir> --target sign-latest
   # or a particular tag: host/tools/sign-ci-macos.sh vX.Y
   ```

   Expect four app lines (`tagprogram`, `tagmonitor`, `tagcalibrate`,
   `tagview`), twelve tool lines, `stapled ticket ok` and
   `image assessment ok`. Any other count means the install set changed:
   check it against `HOST_RUST_SHIPPED_TOOLS` and `host_cli_install_targets`
   before shipping. Report the DMG's SHA-256 and the run it came from. It takes
   several minutes and needs the network.
4. Ask the user to install it from the release page on a Mac that has never
   seen the build, launch every app (including Tag Calibrator's 3D view), and
   run `tag-info --help` and `dataprocessing --help`. Only this tests what a
   user gets.
5. The user publishes the draft.

"If something goes wrong" in the procedure covers a missing attestation, an
expired artifact (re-run the workflow), and a release that is not ready yet.
`host/tools/release-macos.sh vX.Y --no-push` builds and signs entirely
locally, without notarizing, when CI cannot be used.

## Windows (not yet)

Releases ship the Windows ZIP **unsigned**. The only profile, `TagDesigns`,
is Private Trust, which Windows still shows as "Unknown publisher". When IU
provides a Public Trust profile, follow "Signing locally" in
`windows-code-signing.md`:

```sh
cmake --build <build-dir> --target sign-latest-windows   # or host/tools/sign-ci-windows.sh vX.Y
```

Then check the first signed ZIP on Windows with `Get-AuthenticodeSignature`.
Sign both packages before publishing. Its "When it fails" table maps 401, 403
and missing-timestamp errors to their causes.

## Afterwards

Third-party notices must match what shipped. When `host/Cargo.lock` or the
Qt version changed, regenerate them before tagging (`LICENSES/README.md`).
