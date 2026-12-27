# Hito 3: notas de la ejecución (registro técnico)

Decisiones que tomó Claude durante la ejecución del plan `2026-12-14-globbie-hito3-vivo.md` y pendientes menores que quedaron aplazados. Es el registro de trabajo, en inglés técnico, copiado tal cual. Las decisiones que cambian lo que ve el usuario están en el diseño, sección «Decisiones de Claude del hito 3 (corregibles)».

## Decisiones (Ruling)

- Ruling: keep `$` in the allowed set (restoring an original IME with an inner class must work; spec rule 5 restore keyboard first) but ime enable/disable/set argv must single-quote the id ('…'), safe because validate forbids `'` — cost if wrong: an IME with `$` fails to switch, caught by default_input_method check.
- Ruling: reviewer Minor 1 (install over a pre-existing user app is journaled as Globbie's → "Restaurar todo + desinstalar apps de Globbie" could remove the user's own app) reclassified Important (I3) — incorrect behaviour with data loss; global constraint says only apps Globbie installed are removable. Cost if wrong: one extra small fix.
- Task 6: fix round 2/5 (CI Windows paths, test-only join components; commit 4215773). Ruling: Windows CI run on the pushed head is the re-review for this test-only fix — a reviewer on Linux can't verify Windows separators; cost if wrong: CI stays red and I re-open.
- Ruling: D8 clause 3 ("no unexplained priority-1 install failure") is owned by Task 11 (Tauri command holds last InstallOutcome per session and folds it into the gate answer) — CARRY to Task 11 dispatch; install_gate's unused _original/_journal params may be dropped there.
- Ruling: NotifRow.done = Doze whitelist only (plan-mandated signature has no Adb) — accepted; apply is idempotent; add a doc comment + test for done — cost if wrong: step-7 row shows done while AppOps missing.
- Ruling: manual_rules AlreadyDone gap (journal has no line) — CARRY to Task 12/13: guide command merges manual_rules with NotifRow.done rows from the catalog; require-all-4 part is fixed now (I3).
- Ruling: skipped RED — accepted with the partial mutation check; fix round tests must be written failing first.
- Ruling: plan defect — brief said viewBox 360x640 but SlideViewer frame is aspect-ratio 360/780 (ui/src/theme.css:72) and existing SVGs are 360x780; a 640 SVG letterboxes and highlight % would misalign. New SVGs must be 360x780 with highlights recomputed — sent to implementer before review. Cost if wrong: one redraw.
- Ruling: gestos-globales vía 1 (SolCube) must be visible to Novato (only_novato true/unset); only vía 2 false — per brief.
- Ruling: «Añadir otra app» as validated text field (no list command) accepted as known deviation; backend validates against live third-party set. Cost: less friendly for Intermedio users; follow-up = list command + selector.
- Task 13: fix round 1 commit 1be7036 (also disables Continuar while list partial — Ruling: accepted, conservative; retry available; cost: user blocked if manual_rules keeps failing)
- Ruling: for UninstallOnPhone entries, a package that is still installed (enabled OR disabled, in the current snapshot) must be offered — disabled is not the end state for these (D9: Detri wants them uninstalled; 43 of them are already disabled on the real phone). Cost if wrong: a few extra prompts the user can skip. Sent to implementer before review.
- Task 15: fix round 1 commit b17b033 (NotInstalled text kept — Ruling: accepted, phone path has its own text)
- Ruling: this is a product gap, not a doc gap — FINAL WAVE: PhoneUninstall gets «Parar aquí» (ends the round, runs the postcheck, leaves untouched apps as they are, still disabled) and, after done, «Empezar» again for apps still installed; guide updated to use it. Cost if wrong: extra button.
- Ruling: fix wave includes C1, C2, I1-I10 and the cheap safety/UX minors (Gboard usable_now, app-install-progress rename, notifications_gate reason, LostPanel in step 4, save_progress updated, slide-dot wait guard, T16 doc nits). Deferred: requires not enforced, last_installs memory-only, check_install_ids accepts unticked rows, report counts, HistoryView installs — cost if wrong: small UX gaps, no phone risk.
- Ruling: fix it in a residual round — unresolved_alert counts restorable installs of the alert batch; step-4 StopPanel restore offers uninstalling Globbie's installs; plus the partial-restore lastStop mismatch, failed mid-round postcheck still offering «Empezar», and install_dropped skipping postcheck when the post-install read fails. — binding red-alert rule — cost if wrong: one more small round.
- FINAL WAVE residual round: commits 73ac8d1..0770d03. Ruling: concerns accepted (pre-round journals lack batch — step 4 never shipped to Detri; backup-only installs don't hold alert open — else unresolvable).

## Pendientes menores aplazados

- Task 1: minor (deferred): third copy of Namespace→&str match (write.rs:130, snapshot.rs:286, test_support.rs:92)
- Task 1: minor (deferred): no tests for package() of Ime*/OpenSettings, bad IME package part, validate on OpenMarket/UninstallApp
- Task 1: minor (deferred): install_builds_argv temp dir leaks on failure, PID-only name
- Task 1: minor (deferred): #[allow(dead_code)] on Adb::install/INSTALL_TIMEOUT — remove in Task 6
- Task 1: minor (deferred): is_setting_value accepts "" and leading '-'
- Task 1: minor (deferred): `$` test only for ImeSet, not ImeEnable/ImeDisable
- Task 2: minor (deferred): `recorded`/`wrote` locals redundant in apply_tweaks
- Task 2: minor (deferred): TweakOutcome.results not in input order (rejected first) — CARRY to Tasks 4/6/8/13: consumers must match by Tweak, not zip by index
- Task 2: minor (deferred): whitelisted() duplicates snapshot.rs parse_deviceidle
- Task 2: minor (deferred): precheck_tweak IME branch uses packages.all, not usable_now (disabled Gboard passes)
- Task 2: minor (deferred): no apply_tweaks tests for JournalFailed/RedAlert/WrongDevice/>8 batch split
- Task 2: minor (deferred): test name doze_and_ime_are_applied_and_restorable overclaims
- Task 2: minor (deferred): check_batch runs for all-AlreadyDone batch
- Task 2: minor (deferred): circular module deps journal↔tweaks, safety→tweaks
- Task 2: minor (deferred): hito2_journal_still_reads not a frozen old-format fixture
- Task 3: minor (deferred): restorable_installs filters restored before dedupe → older duplicate install lines resurface
- Task 3: minor (deferred): check_restore_target ignores installs → install-only history "nothing to restore" — CARRY to Task 11/13 (uninstall_installed option)
- Task 3: minor (deferred): entry.original fallback untested; untouchable/dup install skip untested
- Task 3: minor (deferred): restore doc comment over-long line
- Task 3: minor (deferred): ui/src/api.ts FinalReport lacks tweaks_failed/tweaks_pending — CARRY to Task 11
- Task 4: minor (deferred): apply_debloat freezes appfilter for any caller (no InstallerX check) — final review: confirm cleanup UI never offers appfilter
- Task 4: minor (deferred): bypass.rs:248 ForceStop error swallowed (`let _`)
- Task 4: minor (deferred): `needed` expr duplicated 3x in bypass.rs
- Task 4: minor (deferred): Shield AppOp items never AlreadyDone
- Task 4: minor (deferred): untested: Flag AlreadyDone, flags-stopped→no freeze, freeze-stopped
- Task 4: minor (deferred): 3 Shield items same package, UI distinguishes only by order — CARRY to Task 13
- Task 5: minor (deferred): invalid catalog regex silent → add test compiling every catalog regex
- Task 5: minor (deferred): CDN 403/429 reuses "GitHub 60/hour" message
- Task 5: minor (deferred): no size/Content-Length integrity check
- Task 5: minor (deferred): http.rs redirect policy not restricted to https GitHub hosts
- Task 5: minor (deferred): no 429 test, no AllMatchingApks fetch_app test; valid_repo accepts "."; safe_component collisions
- Task 6: minor (deferred): journal write error via `?` drops earlier results in batch
- Task 6: minor (deferred): late tap after NotConfirmedOnPhone installs unjournaled
- Task 6: minor (deferred): install_dropped picks arbitrary new package; update records none
- Task 6: minor (deferred): safe_component collisions between split names
- Task 6: minor (deferred): untested Success-but-absent and Downgrade branches; journal version is sanitized tag
- Task 6: minor (deferred): io::copy disk-full error shown as Unreadable; duplicate entry names don't count toward 64
- Task 7: minor (deferred): keyboard_choices is_default=true branch untested
- Task 7: minor (deferred): open_in_play_store ignores "Error:" on stdout with exit 0
- Task 7: minor (deferred): installed_now untested; google_sim duplicates Env::new setup
- Task 7: minor (deferred): set_keyboard swallows read error into generic Failed message
- Task 8: minor (deferred): policy_action().is_some() extra filter in layer 3 — add comment in fix round
- Task 8: minor (deferred): notifications_gate may count restored lines as unmet — check in fix round if a Restored status exists
- Task 8: minor (deferred): progress counters restart in layer 3
- Task 8: minor (deferred): Err arm of layer-3 match untestable (apply_tweaks never Errs); one_of_four test not mutation-checked
- Task 9: minor (deferred) PRIORITY: save_progress only sets `updated` when empty — always set now
- Task 9: minor (deferred) PRIORITY: open_on_phone ignores "Error:" on stdout with exit 0 (same as T7 open_in_play_store) — fix both in final wave
- Task 9: minor (deferred): Setting.key/package not validated in load_guide (read-only); partial .tmp not removed on write failure
- Task 10: minor (deferred) PRIORITY: installerx-shevery slide order — pairing Shevery must come before authorizing InstallerX
- Task 10: minor (deferred) PRIORITY: tts-voz-google first slide shows «Idioma e introducción de texto» but open=TTS_SETTINGS jumps past it
- Task 10: minor (deferred): single highlight when body names 2-3 items (instalador-seguridad, gestos-escritorio, gestos-globales); dual-SIM slide reuses assistant highlight; test doesn't assert open/check; F.3 quick-launch bar step missing
- Task 11: minor (deferred) PRIORITY: red alert not enforced PC-side in new write commands/mark_step (same as apply_debloat) — final review
- Task 11: minor (deferred) PRIORITY: `requires` (ShizuCallRecorder→Shevery) not enforced in check_install_ids
- Task 11: minor (deferred): install-progress two payload shapes (UI tasks must unsubscribe); InstallResult serializes {kind,message} — decision recorded; apply_bypass doc says debloat-progress; set_keyboard returns Err if progress save fails after write; vivo() test helper uses join("../profiles"); commands.rs 2893 lines → consider commands/steps.rs; History.test.tsx formatting; last_installs memory-only (document in test guide); restore error order changed (acceptable)
- Task 11: minor (deferred): set_keyboard core Err (journal save) exits before flag is set
- Task 12: minor (deferred): drop/keyboard writes don't set `writing`; install.lost unused; phase.other leaks raw string; installed rows unchecked-disabled; drop loop aborts on first error; keyboard_failed concatenation
- Task 13: minor (deferred): shield order coupling (SHIELD_OPS index vs Rust order) untested; extra package can't be removed and raw error; uninstall checkbox always shown (needs installed flag in HistoryView); es.json debloat.report key name / notif.what prefix inconsistency
- Task 14: minor (deferred) PRIORITY: slide dots jump past a wait slide (SlideViewer.tsx:168) — defeats «Saltar espera» only Avanzado
- Task 14: minor (deferred): empty accepted-partial rules list not treated as noApps (PhoneSettings.tsx:250); store `progress` field unused/stale, not cleared in backToConnect
- Task 15: minor (deferred): stray batch 0 when no phone entry; rounds can share a batch; errors shown only in final summary; manual check ignored during in-flight poll; skipped test starts enabled; no appfilter+UninstallOnPhone test; rollback skips precheck(Disable); double snapshot refresh; it.name vs nameOf
- Task 15: minor (deferred): stale phone baseline reused if a round never reached postcheck (false-positive only)
- Task 16: minor (deferred): guide section numbers vs step numbers; «Un app» typo; «aceptando «Aceptar»»; navigation to step 5 not explained; ShizuCallRecorder not-installed case
- FINAL WAVE: minor (deferred): phone round is one journal batch (restore last batch = whole round); failed starts not counted toward 8; crash-log read failure shown as lost phone; debloat_plan reconcile red alert not shown until next action; phase strings not pinned by Rust test; notifications_gate non-lost package_state error raw
