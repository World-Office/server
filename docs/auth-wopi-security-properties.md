# Security property ledger — the auth/WOPI surface (X24-AUDIT)

Measured 2026-12-28 (this worktree, `wc -l`): the authentication/authorization
surface is **4,604 lines with 4 pre-existing tests** in the auth module. The
route counts quoted below come from the parse at audit time; the current
gated set is noted where it changed (X26-AUTHGAPS).

| file | lines | pre-existing tests |
|---|---|---|
| `core/crates/wo-docserver/src/auth.rs` | 291 | 4 |
| `core/crates/wo-docserver/src/wopi.rs` | 1,824 | 0 (lock-proxy pins live in `wopi_tests.rs`) |
| `services/identity-service/src/main.rs` | 1,792 | 14 (bin tests, none on sessions) |
| `services/api-gateway/src/main.rs` | 697 | 13 |

No campaign had ever audited it. This ledger is the audit's artifact: every
enumerated property → the test that pins it → the verdict. **Nothing is
skipped.** Where a property HOLDS the test proves it; where it does NOT hold
the test pins the MEASURED behaviour and the finding is recorded here (the
audit's rule — no fix-and-forget, no deleted tests, no re-tiered floors).

How to read the verdicts: `HOLDS` = the property is true today and the named
test fails if it regresses. `FINDING` = the property is false today; the named
test pins the disproving behaviour and fails if the code changes silently in
either direction (fixed ⇒ update the register + delete the finding test with
evidence; still broken ⇒ the pin holds you honest).

## P1 — AUTHENTICATION REQUIRED (every mutating route, not a sample)

The walk parses the real route table out of `lib.rs` at test time
(`auth_audit::parse_route_table`), so newly added mutating routes are audited
the moment they are registered. Measured by the parse at audit time: **61
route registrations, 29 mutating** (method ≠ GET) — 23 gated `/api/*`
mutations, 1 by-design public bootstrap route (`/api/auth/login`, its own
property below), and 5 non-`/api` mutations (`/wopi/files/{file_id}`,
`/wopi/files/{file_id}/contents`, `/wopi/files/{file_id}/put_relative_file`,
`/ai/generate`, `/hosting/wopi/{*path}`). **Current state (X26-AUTHGAPS)**:
the same walk now sees 24 gated mutations — the 23 `/api/*` legs plus
`POST /ai/generate`, which `require_api_auth` gates by exact path match —
and the three `/wopi/files/*` proxy legs answer 401 to the forged-token
probe the walk sends; only `/hosting/wopi/{*path}` stays public, by the
recorded decision under X24-F3 below.

| # | Property | Pinned by | Verdict |
|---|---|---|---|
| P1.1 | With `DOCSERVER_AUTH_ENABLED=true` + `DOCSERVER_API_TOKEN` set, every mutating `/api/*` route (all 23, POST/PUT/DELETE, full walk) answers **401** to an unauthenticated caller — and since X26-AUTHGAPS so does the one non-`/api` mutation that carries server spend (`POST /ai/generate`, gated by exact path match) | `wo-docserver::auth_audit::p1_every_mutating_route_rejects_unauthenticated_request` | **HOLDS** (X24-F1 closed; X24-F3 stays public by recorded decision, below) |
| P1.2 | `/api/auth/login` (documented bootstrap exemption) still **rejects a wrong credential** — 401, no session minted for `{"token":"wrong"}` or `{}` | `wo-docserver::auth_audit::p1_login_rejects_invalid_credentials` | HOLDS |
| P1.3 | The gate exempts **only** the `/api/auth/` prefix and accepts the valid bearer: wrong token → 401 on `/api/documents`, `/api/upload`; `/api/auth/status` stays reachable; correct shared token → 200 | `wo-docserver::auth_audit::p1_api_gate_exempts_only_the_bootstrap_prefix` | HOLDS |
| P1.4 | The route-walk parser is honest (method chains `get(x).post(y)`, `axum::routing::delete`, `any`, macro `concat!` paths skipped) | `wo-docserver::auth_audit::p1_route_table_parser_handles_macros_and_method_chains` | HOLDS (meta) |

**X24-F1 (route `/ai/generate`, claim disproven: "every mutating route rejects
an unauthenticated request")** — CLOSED (X26-AUTHGAPS, 2026-12-29). As
measured at audit time: the route was registered OUTSIDE the `/api/` prefix
that `require_api_auth` enforced (`lib.rs`:
`.route("/ai/generate", post(ai::ai_generate))`), so with the gate fully ON an
unauthenticated POST reached the route and the measured answer was **415**
(the `Json` extractor rejecting the empty body) — the request was *processed*
without any credential, i.e. the LLM-spend route was not access-controlled.
The fix brings the leg under the gate WITHOUT moving the route (the path is
an external contract: the WASM plugins and the helm chart call
`POST /ai/generate` verbatim): `require_api_auth` now gates
`auth::GATED_NON_API_ROUTES` (`["/ai/generate"]`, exact path match) in
addition to the `/api/` prefix. Enforcement stays opt-in — gate-off
(same-network dev) deployments keep the leg reachable, exactly like `/api/*`.
Pinned by `p1_ai_generate_sits_under_the_auth_gate`: gate ON + no credential
⇒ **401** before the route is reached; gate ON + valid shared token ⇒ the
request passes the gate (the extractor's 415 on the empty body, now only
WITH a credential); gate OFF ⇒ reachable, the dev contract unchanged. The
route-walk (P1.1) dropped the leg from its finding register, so a regression
re-fails the walk immediately.

**X24-F3 (route `/hosting/wopi/{*path}`, same claim)** — RECORDED DECISION +
closure (X26-AUTHGAPS, 2026-12-29). **The decision: this leg stays
deliberately public.** As measured at audit time it is registered with
`any(...)` — which includes the mutating POST of the OCIS collaboration flow
— and outside the `/api/` gate; an unauthenticated POST is answered **200**.
It cannot be brought under the bearer gate without breaking the flow it
exists for: the caller is the user's BROWSER, redirected from the OpenCloud
Web UI, and the credential the flow carries is the WOPI `access_token` in the
form body — a browser holds no service bearer / API key to satisfy
`require_api_auth`. **The evidence that it exposes nothing sensitive:** the
handler returns only an HTML redirect shell; every value in it is caller
input or a fixed route table (editor type → one of five known routes; the
minted `wopi_<file_id>`; the echoed query params), it reads no server-side
state and returns no bytes, and the WOPI access_token it carries is validated
where the resource actually is served — the `/wopi/files/*` proxy legs
(signature + expiry in jwt mode) and by OCIS upstream on every proxied call.
**The one thing the leg DID expose — and which is fixed here, not waived —
was the state-growth vector the audit named:** `wopi_docs.register` minted a
registry entry per distinct caller-supplied `file_id`, unbounded and
unauthenticated. The store is now a bounded ring
(`wopi_doc::MAX_WOPI_DOC_SESSIONS = 1024`): at capacity the oldest session is
evicted before the insert, so an unauthenticated flood can never grow the map
past the cap (trade-off recorded: a genuine session squeezed out by an active
flood re-registers on the next hosting entry, and the registration
timestamps are strictly monotonic so "oldest" is exactly "first registered").
Pinned by `p1_hosting_wopi_stays_public_by_decision_and_is_state_bounded`:
the 200 redirect shell under the fully-ON gate is asserted as the DECISION
(it flips ⇒ re-audit, not silently), and the bound is proven at cap + 25
registrations — size pinned at the cap, first-registered evicted, freshest
alive. The route-walk (P1.1) keeps the leg in its register, so if a future
change ever gates it the walk forces the register and this section to be
updated.

## P2 — TOKEN VALIDATION

Session JWTs (`auth.rs`, HS256 with `JWT_SECRET`) and WOPI access tokens
(`wopi.rs::WopiClient::validate_token`, HS256 with the shared secret), pinned
against jsonwebtoken 12.0.0 (`Validation::default()`).

| # | Property | Pinned by | Verdict |
|---|---|---|---|
| P2.1 | Session token signed with a foreign secret is rejected | `auth_audit::p2_session_token_wrong_signature_is_rejected` | HOLDS |
| P2.2 | Tampered session payload fails signature verification (subject flip with the original signature) | `auth_audit::p2_session_token_tampered_payload_is_rejected` | HOLDS |
| P2.3 | Session token expiry is enforced (`ExpiredSignature`) | `auth_audit::p2_session_token_expired_is_rejected` | HOLDS |
| P2.4 | `alg: none` session token is rejected | `auth_audit::p2_session_token_alg_none_is_rejected` | HOLDS |
| P2.5 | Algorithm confusion rejected — a *validly signed* HS512 session token is refused (accepted set is exactly `[HS256]`) | `auth_audit::p2_session_token_alg_confusion_hs512_is_rejected` | HOLDS |
| P2.6 | Session token issuer is checked (`iss != "wo-docserver"` → rejected even under our own secret) | `auth_audit::p2_session_token_foreign_issuer_is_rejected` | HOLDS |
| P2.7 | Session token audience is strict-when-present — a token presenting any `aud` claim is rejected (`InvalidAudience`), so another service's token cannot be replayed | `auth_audit::p2_session_token_foreign_audience_claim_is_rejected` | HOLDS |
| P2.8 | WOPI token expiry is enforced | `auth_audit::p2_wopi_token_expired_is_rejected` | HOLDS |
| P2.9 | WOPI token signature verified (different secret → rejected) | `auth_audit::p2_wopi_token_wrong_secret_is_rejected` | HOLDS |
| P2.10 | `alg: none` WOPI token rejected | `auth_audit::p2_wopi_token_alg_none_is_rejected` | HOLDS |
| P2.11 | WOPI token audience strict-when-present (foreign `aud` → rejected) | `auth_audit::p2_wopi_token_foreign_audience_claim_is_rejected` | HOLDS |
| P2.12 | WOPI token **issuer** is checked | `auth_audit::p2_wopi_token_foreign_issuer_is_rejected` | **HOLDS** (was **FINDING X24-F2**, closed X26-AUTHGAPS) |

**X24-F2 (claim `iss` of the WOPI access token)** — CLOSED (X26-AUTHGAPS,
2026-12-29). As measured at audit time: `Claims` had no `iss` field and the
validation set no expected issuer, so a token minted by ANY issuer under the
same shared secret was accepted (measured: `validate_token` returned Ok for
`"iss":"https://attacker.example"`). The fix adds `iss: Option<String>` to
`Claims` and enforces the **provider/verifier agreement** in
`WopiClient::validate_token`: the only issuer the provider side
(`encode_token`, used by the put-relative mint) stamps is the module constant
`WOPI_TOKEN_ISSUER` (`"wo-docserver"`), and the verifier rejects any token
that PRESENTS a different one (mismatch ⇒ error, never a silent accept).
The check is **strict-when-present** — the same compatibility rule the
audience pin P2.11 records: real OCIS collaboration tokens omit `iss`
(their documented shape carries only `WopiContext`/`exp`), so demanding the
claim unconditionally would 401 every real OCIS-issued WOPI token; an
issuer-less token still has to present a valid signature + unexpired `exp`,
so trust never rests on more than secret possession + issuer agreement.
Pinned by `p2_wopi_token_foreign_issuer_is_rejected`: foreign issuer under
our own secret ⇒ rejected with an `issuer mismatch` error; agreed issuer ⇒
accepted; the provider mint path round-trips; the issuer-less OCIS shape
stays valid. (Follow-up if the strict variant is ever wanted: a
`WOPI_TOKEN_ISSUER`-style config knob plus an OCIS-side mint change — not
taken here because it breaks every deployed OCIS token without a migration.)

## P3 — WOPI CORRECTNESS (lock lifecycle + discovery shape)

This docserver is the lock authority (`WopiLockStore`, 15-min TTL).

| # | Property | Pinned by | Verdict |
|---|---|---|---|
| P3.1 | A conflicting live holder cannot LOCK, UNLOCK or REFRESH — every verb answers Conflict naming the current holder + reason | `auth_audit::p3_conflicting_holder_cannot_lock_unlock_or_refresh` | HOLDS |
| P3.2 | UNLOCK requires the holder's id; unlocking an unlocked file is a Conflict (never silent success); a freed file is immediately re-lockable | `auth_audit::p3_release_requires_the_holder_and_frees_the_file` | HOLDS |
| P3.3 | A stale (expired) lock stops binding the file — lazily dropped, takeover by a fresh holder succeeds without an UNLOCK dance | `auth_audit::p3_stale_lock_expires_and_stops_binding_the_file` | HOLDS |
| P3.4 | Re-LOCK by the same holder reaffirms (MS-WOPI idempotency) and **extends** the expiry | `auth_audit::p3_reacquire_by_same_holder_refreshes_the_expiry` | HOLDS |
| P3.5 | Bytes-level stale-lock bypass is closed: with a live lock held by A, an upload presenting B's lock is **409** + `X-WOPI-Lock: A` + failure reason, decided locally BEFORE any upstream write (upstream = closed port; a proxy attempt would surface as 502) | `auth_audit::p3_putfile_under_a_live_lock_requires_the_holder_lock` | HOLDS |
| P3.6 | Discovery payload shape: well-formed `wopi-discovery` XML, `<policy>` block with `<Locks/>`, every `edit` action carries `requires="locks,update"`, every `urlsrc` anchored at the configured public URL, no `WOPISrc=` in urlsrc | `auth_audit::p3_discovery_payload_shape_declares_policy_locks_and_update_requirements` | HOLDS |

(Endpoint-level lock pins pre-date this audit: `wopi_tests.rs`
`wopi_lock_acquire_returns_200_and_echoes_lock_id`,
`wopi_lock_conflicting_lock_is_409_with_failure_reason`,
`wopi_unlock_validates_the_lock_id`, `wopi_refresh_lock_extends_but_never_takes_over`,
`wopi_lock_store_expires_stale_locks`, `wopi_put_file_validates_lock_and_reports_size_and_etag`.)

## P4 — PATH TRAVERSAL (every file-serving leg)

| # | Property | Pinned by | Verdict |
|---|---|---|---|
| P4.1 | `/dictionaries/{*path}` rejects `..` segments — raw (`../..`), percent-encoded (`..%2f..`), and embedded (`en-US/../../../etc/hosts`) all answer 403 | `auth_audit::p4_dictionary_rejects_dotdot_traversal` | HOLDS |
| P4.2 | The dictionary leg cannot be walked out of its root with an **absolute** target | `auth_audit::p4_dictionary_absolute_targets_are_contained_in_the_root` | HOLDS (was **FINDING X24-F4**, closed X25-TRAVERSAL) |
| P4.3 | The editor-asset legs cannot be walked out of the UI root with an **absolute** target | `auth_audit::p4_editor_assets_absolute_targets_are_contained_in_the_ui_root` | HOLDS (was **FINDING X24-F5**, closed X25-TRAVERSAL) |
| P4.4 | The UI fallback (ServeDir replacement) rejects `..` (raw + encoded) and neutralizes absolute targets (`//etc/hosts`, `%2fetc%2fhosts` degrade to misses inside the root); in-root control file still serves 200 | `auth_audit::p4_ui_fallback_rejects_traversal_and_absolute_targets` | HOLDS |

**X24-F4 (route `/dictionaries/{*path}`)** — CLOSED (X25-TRAVERSAL,
2026-12-29). As measured at audit time: the `..` guard existed but the
`Path::join` was not canonicalized, so a percent-encoded absolute target made
`join` DISCARD the dictionaries root and `GET /dictionaries/%2fetc%2fhosts`
served `/etc/hosts` with **200** and the exact file bytes (X24 measurement,
quoted verbatim above). The fix follows the P4.4 pattern: after the join the
handler canonicalizes both the dictionaries root and the joined path and
refuses anything that resolves outside the canonical root
(`editor_serve::contained_under` — resolved-outside ⇒ **403**, missing ⇒ 404).
Pinned by `p4_dictionary_absolute_targets_are_contained_in_the_root`, which
fails against the pre-fix handler (verified: with the vulnerable
`editor_serve.rs` stashed, both absolute-target pins answer 200 with the
out-of-root bytes and the test panics) and proves the positive path too (an
in-root dictionary still serves 200 with its exact bytes against a hermetic
`DICTIONARIES_DIR`).

**X24-F5 (route `/editors/{type}/{*asset_path}`)** — CLOSED (X25-TRAVERSAL,
2026-12-29). Same join-without-canonicalization class in
`serve_editor_assets`: the capture is percent-decoded by the `Path`
extractor, the `..` guard passed an absolute target untouched, and
`editor_ui_dir/word.join("/etc/hosts")` resolved to /etc/hosts with **200**
(X24 measurement). Same containment as F4 on the app's UI directory; the
index leg (`/editors/{type}/`) carries it too for defense in depth. The
sibling leg `/word/assets/{*asset_path}` prepends `assets/`, which keeps the
join relative — that variant stays neutral and is pinned in the same test.
Pinned by `p4_editor_assets_absolute_targets_are_contained_in_the_ui_root`,
which fails against the pre-fix handler (verified as above) and keeps the
in-root index/asset controls serving 200.

## P5 — IDENTITY / SESSIONS (`services/identity-service`, OIDC flow)

Tests live in the `oidc_mod::audit_session_tests` bin-test module (inside the
module so the private session registry can be backdated). The issuer URL is a
closed port so the callback's discovery fetch fails fast — the session
registry's behaviour stays fully observable without network.

| # | Property | Pinned by | Verdict |
|---|---|---|---|
| P5.1 | Session creation: `GET /oidc/login` issues a 303 authorize-redirect carrying a fresh `state` AND registers it; a state the server never issued is **401**, a registered state passes the registry check | `oidc_mod::audit_session_tests::p5_login_registers_a_session_and_unknown_state_is_rejected` | HOLDS |
| P5.2 | Invalidation: a redeemed state is **removed** from the registry (single-use) — replaying the same `state` in a second callback is **401** | `oidc_mod::audit_session_tests::p5_session_state_is_single_use` | HOLDS |
| P5.3 | Expiry: a session backdated past the 10-minute window is pruned at the next login, no longer redeems (401), and cannot starve fresh sessions | `oidc_mod::audit_session_tests::p5_sessions_expire_after_ten_minutes` | HOLDS |

## Floor & method

* **31 pins total**: 28 in `wo-docserver` (`src/auth_audit.rs`, lib tests —
  the gate runs `cargo test --workspace --lib`) + 3 in `identity-service`
  (bin tests, run with `cargo test -p identity-service` — the crate is
  bin-only so `--lib` cannot see them) — at least one per enumerated
  property, zero properties left unnamed, zero skipped/ignored.
* The walk parses the route table from `lib.rs` source (`include_str!`) so the
  audit cannot go stale: add a mutating route ⇒ it joins the walk.
* Findings are recorded, not silently dropped. **All five X24 findings are
  now closed with evidence, none silenced**: **X24-F4 and X24-F5 were
  CLOSED** by X25-TRAVERSAL (2026-12-29) with canonicalize + `starts_with(root)`
  containment on both legs — their pins were flipped to containment proofs
  (`p4_dictionary_absolute_targets_are_contained_in_the_root`,
  `p4_editor_assets_absolute_targets_are_contained_in_the_ui_root`), each of
  which was verified to FAIL against the pre-fix handler, so the hole can
  neither come back nor have been "fixed" on paper only. **X24-F1 and
  X24-F2 were CLOSED** by X26-AUTHGAPS (2026-12-29) — F1 by gating
  `POST /ai/generate` (`auth::GATED_NON_API_ROUTES`), F2 by the WOPI-token
  issuer agreement (`Claims.iss` + `WOPI_TOKEN_ISSUER`) — with their pins
  flipped in place to rejection proofs
  (`p1_ai_generate_sits_under_the_auth_gate`,
  `p2_wopi_token_foreign_issuer_is_rejected`). **X24-F3 is recorded as a
  deliberate-public decision with its state-growth vector fixed** (the
  bounded `WopiDocStore` ring), pinned by
  `p1_hosting_wopi_stays_public_by_decision_and_is_state_bounded`. The test
  COUNT did not change at any step (28 pins in `auth_audit.rs`, exactly as at
  audit time; rename-in-place, assertions strengthened, controls added) —
  no finding test was deleted, weakened or inverted to pass.
* Measured-surface numbers at the top are from `wc -l` on this worktree at
  audit time; route counts come from the parsed table itself.
