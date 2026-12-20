# Private preparation and launch-day sequence

Nothing in this branch publishes the repository, a site or a Release. The current branch is based on `origin/main` `d2f4256`; current feature fixes may merge independently. The owner coordinates the public moment. OpenDive's practical advice is reflected in the static `site/`, relative URLs, linked English/Chinese README files, real operation/install entry points and a post-release `/releases/latest` link.

## Can finish while the repository is private

1. Review this branch / draft PR, static site, synthetic media fixtures, installation instructions and bilingual release drafts. English remains the default README; Chinese is separate and mutually linked.
2. Run `python3 scripts/build-site.py`, `python3 scripts/check-site.py`, and the existing `./scripts/check.sh`. Preview at `/` and `/zh/` on desktop and mobile widths. Check keyboard navigation, reduced motion, screenshot controls and all source/install links.
3. Read the [redacted audit](./AUDIT.md), confirm findings and approve any history/identity remediation. The audit is read-only; do not assume deleting a current file removes earlier revisions, PR refs, commit identities or CI metadata. Do not push all local branches/tags.
4. Settle [ownership, project license and dependency obligations](./LICENSE-REVIEW.md). This work does not make that choice for the owner.
5. Rehearse an arm64 DMG locally with `python3 scripts/package-macos-dmg.py`; verify its `SHA256SUMS.txt` and `hdiutil verify`. Run `python3 scripts/smoke-macos-install.py` to test a relocated app with a fresh data home, developer files denied and network denied. Preserve exact compiler versions, final commit and generated dependency lock. A private rehearsal is not a public binary approval.
6. Decide the distribution track: source preview first, or a separately reviewed signed binary. Source-first can proceed once rights/history and final functional acceptance are resolved; it does not require buying a domain or creating signing credentials.

## Requires the final feature integration

1. Rebase/merge only after checking the coordinator's accepted feature scope. Recheck platform/privacy claims against that exact revision, especially any sync, model discovery or iPhone changes. Regenerate native captures if visible behavior changed.
2. Rerun the full existing suite, app release build, site build, link checks and install rehearsal from the **final commit**. Test a clean source clone with empty build output. Existing shared machine toolchains/caches do not prove first-time installation on a clean physical Mac.
3. Repeat `python3 scripts/audit-launch.py --github --artifact build/Holm.app --artifact build/site-captures` after fetching all intended branches/tags and relevant PR head/merge refs. Its report must have no unexplained gaps. New commits, CI logs and attachments need a new pass. Export only redacted positions/categories/remedies in reports.
4. Resolve any shipped executable containing compiler-generated developer paths before public binaries, or explicitly obtain the owner's decision on that metadata exposure. The rehearsal app is not a scrubbed public artifact.
5. Finalize versions, notices, source pointers, release notes and checksums for the exact assets. Changes to signatures, stapled tickets or DMG content invalidate earlier SHA-256 values.

## Signing and notarization gate

The observed package is ad hoc signed: no Developer ID Application identity was found; hardened runtime was absent; Gatekeeper rejected it; no stapled notarization ticket validated. `notarytool` is installed, but no notarization credentials/profile were inspected, created or used. An installed tool does not establish account access.

For an approved public binary, the owner must provide an authorized Apple Developer Team, usable Developer ID Application identity with its private key, and approved notarization credentials/profile. Choose the final bundle identifier, version, runtime/entitlements and nested-code signing plan. Do not commit personal identities, certificates, profiles or secrets. The current DMG helper deliberately handles ad hoc rehearsal only; review the new signing pipeline separately.

With those conditions met, sign the final app and verify its nested code and hardened runtime. Notarize the signed app archive, inspect acceptance, staple/validate the app, assemble/sign the final DMG as appropriate, notarize/staple/validate the DMG, then compute checksums. Test an actual quarantined download on a separate clean Mac/account, including offline ticket behavior, seed resources, data persistence and export. Do not call local ad hoc verification notarization.

Apple's primary distribution guidance: https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution

## Launch day — owner-authorized actions, in order

1. Confirm the exact final revision, completed functional checks, rights/license decision, history/identity decision, media review and approved distribution track. Verify private vulnerability reporting is enabled before advertising it. The owner explicitly authorizes repository visibility and timing.
2. Apply the approved repository visibility/history plan. This branch never changes visibility or history. Recheck anonymous access from a signed-out browser; private credentials are not evidence of public access.
3. If publishing a Release, create the final tag/release at the accepted commit with the final EN/中文 notes and only verified assets, checksum file, matching notices and source pointers. If binary gates remain unresolved, choose the honest source-only path; do not upload the private rehearsal DMG.
4. When a stable Release and assets exist, update `site/release.json` to `published` with exact URLs and truthful signing flags; run `python3 scripts/build-site.py --verify-release`. This enables the `/releases/latest` notes link only after it can resolve. Otherwise retain `source` state. Update license and platform copy to the approved final facts.
5. Only after deployment is authorized, install `docs/launch/pages.yml.example` as `.github/workflows/pages.yml`, select GitHub Actions in Pages settings, review action versions/permissions, then manually dispatch from `main`. It refuses private repositories and has no push trigger. The example publishes only `build/site`; it needs no domain purchase, DNS changes, analytics or paid hosting. GitHub Pages settings/plan availability must be confirmed at that point.
6. Verify the actual project-site path (normally the account's Pages URL plus `/holm/`), English/Chinese switch, full screenshots, mobile layout, keyboard access, GitHub/install/download links and SHA-256 after deployment. Set the repo homepage only to the verified URL. Keep rollback available via the previous Pages artifact/site revision or revert the manual deployment.
7. Only the owner-approved announcement follows. No announcement, domain/DNS operation or external deployment is authorized by this preparation branch.

GitHub Pages workflow reference: https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages

## 负责人执行摘要

私库内可先完成网站、真实演示素材、文档、打包演练和只读盘点。公开前必须解决许可／权利归属、历史身份与内部文档痕迹，并按最终功能合流提交重跑验收。当前 DMG 仅是未公证的私下演练，不可直接当作正式下载。公开时先确认仓库与分发事实，再接真实 Release 附件和 `releases/latest`，最后手动部署 Pages 并验收公开入口；本分支不执行这些公开动作。
