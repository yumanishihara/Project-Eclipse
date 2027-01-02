# Licensing Progress

Checkpoint of the order "third-party acknowledgements and licensing documentation". Branch `phase-iii`.

**Completed:** audit of the application, the runtime, the models and the build; `ACKNOWLEDGEMENTS.md`; `apps/desktop/THIRD-PARTY.md` (overview, obligations, disclaimer, points for legal review); license texts in every package (`apps/desktop/scripts/third-party-notices.mjs`, `apps/desktop/licenses/`, `tauri.bundle.conf.json`); checks in `ci.yml` and `macos-app.sh`; unit tests; README link; AUD-03 and AUD-04 in the requirements.

**Verified here:** `npm test`; texts for all libraries of Windows (256) and macOS (261), none missing; licenses on the Hugging Face pages of all seven models and their converted files (2027-01-02).

**Outstanding:** packaged run on Windows and macOS with the new files; final report; then switch off the recurring check-in.

**Unresolved:** see "For review before publishing or selling" in `apps/desktop/THIRD-PARTY.md`. Not opened, because the network of this environment does not allow them: docs.nvidia.com, learn.microsoft.com, nsis.sourceforge.io, www.rust-lang.org, boringssl.googlesource.com.

**Exact next step:** look at the newest run of `ci.yml` on `phase-iii` started by `workflow_dispatch`. If "Windows installer" and "macOS tests" passed, write the report.
