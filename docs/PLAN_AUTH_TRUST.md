# PLAN — Identity, Assurance & Authorization

**Status:** security architecture contract (companion to [PLAN_FLEETS.md](./PLAN_FLEETS.md))  
**As-built:** [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md) · [A2A_AUTH_AND_FLOW.md](./A2A_AUTH_AND_FLOW.md) · `coop-domain` / `coop-identity`  
**Redis persistence:** [PLAN_REDIS.md](./PLAN_REDIS.md) (Identity keys, `identity_revision`, scoped grants)  
**Rename note:** formerly “AuthN, trust, and AuthZ” — **trust** here is split into **authority** (roles/permissions) and **assurance** (proof strength).

```text
Identity   → who is acting
Assurance  → how strongly they proved it
Authority  → what permissions they hold
Fleet      → where they may act (pilot boundary)
```

**Three non-negotiable rules**

1. **Proof never grants authority.** Strong AuthN does not create permissions. Admin roles do not strengthen authentication evidence.  
2. **Authority never implies Fleet membership.** No role (including Admin/Service) bypasses membership by itself; exceptions are explicit, scoped grants.  
3. **Authorization is evaluated at the operation boundary.** A live connection, old workflow, or cached roster is not a permanent grant.

\[
\begin{aligned}
\text{Authorized} ={}&
\text{Authenticated}
\land \text{IdentityValid}
\land \text{PermissionGranted}
\land \text{AssuranceSufficient}
\land \text{FleetMembershipValid}\\
&\land \text{TargetMembershipValid}_{\text{(A2A only)}}
\end{aligned}
\]

Fleet resource rules live in [PLAN_FLEETS.md](./PLAN_FLEETS.md). This plan owns Identity + assurance + permission composition and how Hub wires them to Fleet.

---

## 1. Purpose

Make five concepts **mathematically and operationally** distinct:

| Concept | Answers | Owned by |
|---------|---------|----------|
| **Identity** | Who authenticated? Canonical principal / optional agent | Identity BC |
| **Assurance** | How strong is the proof? | Identity (evidence) |
| **Authority** | What permissions does the principal hold? | Identity (roles → permissions) |
| **Fleet membership** | May they act in this pilot? | Registry (enforced by Hub) |
| **Authorization decision** | Composition of the above for this operation | Hub composes; shared contract |

Legacy `TrustScore` mixed authority (role floor) with assurance (proof bump). **Replace that model.**

---

## 2. Today → problems

```mermaid
flowchart LR
  H[Headers] --> A[IdentityAuth]
  A --> P[Principal + Proof]
  P --> T["trust_score = role floor × proof bump"]
  T --> S[authorize_with_trust]
  S --> M[Fleet co-membership]
  M --> D[Dispatch]
```

| Issue | Why it hurts |
|-------|----------------|
| Role floor folded into “trust” | Admin+SharedSecret looks “High”; Reader+mTLS looks “High” for the wrong reason |
| Proof bump raises trust from role | Mixes assurance into authority |
| Service/Admin bypass all fleets | High assurance ≠ every pilot |
| No shared AuthZ contract | Hub / Process / Fleet can drift |
| Runs mostly AuthN-only | Process lacks explicit scope policies |
| Doc said fleets unused for AuthZ | Drift vs reality / fleet plan |

---

## 3. Identity (authoritative and unambiguous)

### 3.1 Mapping

```text
Credential → Principal identity → Identity directory → canonical agent_id?
                                                      → Fleet AuthZ
```

**Identity owns** principal→agent mapping. Do **not** trust `agent_id` from:

- Request bodies / query  
- Unverified JWT claims  
- Raw mTLS proxy headers (only after trusted-proxy + directory map)  
- Caller-supplied tenant fields  

A token may carry an agent claim only if issuer + claim semantics are explicitly trusted **and** the directory mapping is still valid.

```text
PrincipalIdentity {
  principal_id: String,
  subject: String,
  issuer: String,           // "local-api-key" | OIDC issuer | "mtls"
  agent_id: Option<String>, // None = human admin / non-agent principal
  status: Active | Disabled,
}

Principal {
  // persisted card
  id / agent_id binding via directory
  roles: [Reader | Contributor | Operator | Admin | Service],
  status: PrincipalStatus,
}
```

`agent_id` is **optional**: human Admin may AuthN without being a Coop agent. Agent-scoped ops (A2A as speaker, gate actor) require a valid mapping.

### 3.2 Principal kinds (operational)

| Kind | Typical use | Fleet default |
|------|-------------|---------------|
| Agent | Operators / gate actors / peers | Membership required |
| Human Admin | Fleet create / member manage | Explicit admin grants + scope |
| Service | Temporal worker, CI | Explicit **scoped** grants — never blanket |
| Gateway | Routing only | Not unrestricted Fleet access |

---

## 4. Assurance ≠ authority (fix model)

### 4.1 Two dimensions

| Dimension | Values | Source |
|-----------|--------|--------|
| **Authority** | Roles → **permissions** | Identity directory / grants |
| **Assurance** | Low · Medium · High | Authentication evidence only |

\[
\text{ScopeAllowed} = \text{HasPermission} \land (\text{Assurance} \geq \text{MinAssurance})
\]

Fleet membership is a **third** independent conjunct (when the route is fleet-bound).

```text
enum AssuranceLevel { Low, Medium, High }

AuthenticationEvidence {
  method: SharedSecret | OAuth2AccessToken | OpenIdConnect | Mtls,
  assurance: AssuranceLevel,
  issuer: Option<String>,
  authenticated_at: DateTime,
  credential_id: String,
}
```

**Rename:** prefer `AssuranceLevel` in new code; document that old `TrustScore` meant assurance+authority and must not be extended.

### 4.2 Method → assurance (adopted defaults)

| Method | Assurance | Conditions |
|--------|-----------|------------|
| Shared secret | **Low** | Hashed at rest, scoped credential, not role-boosted |
| OAuth2 access token | Depends | Validated iss/aud/sub/exp; map subject via Identity — OAuth2 alone is not AuthN |
| OpenID Connect | Medium or High | Validated ID token + auth context |
| mTLS | **High** only if | Cert validated, identity bound in directory, revocation/expiry policy OK |

**Critical:** SharedSecret stays Low even if the principal is Admin/Service. mTLS does **not** promote Reader to Admin.

### 4.3 Conflicting credentials

If multiple credentials are presented with **conflicting** identities → **reject** (do not silently prefer mTLS-then-JWT-then-key order for different subjects).

Same subject via one chosen method: document precedence only when identities match.

---

## 5. Authority — permissions, not role spaghetti

Prefer explicit permissions; roles are presets:

```text
Permission { resource, action }
// e.g. skill:procurement.search | fleet:run.start | fleet:member.manage
```

Scopes (or policies) bind **permission + min assurance**:

| Operation | Permission (lean) | Min assurance |
|-----------|-------------------|---------------|
| Read fleet list / roster | `fleet:read` | Medium* |
| Create fleet | `fleet:create` | High |
| Patch fleet / status | `fleet:manage` | High |
| Put/Delete member | `fleet:member.manage` | High |
| A2A skill | skill→existing Scope / permission | Low–High as today |
| Run start | `fleet:run.start` | Medium |
| Run signal | `fleet:run.signal` | Medium |
| Run status | `fleet:run.read` | Medium |

\*Prod: authenticated reads; Low only if explicitly classified non-sensitive.

**Invariant:** roles never increase assurance; proof never increases permissions.

```text
assert permissions(reader) == permissions(reader + mTLS)
assert assurance(admin + SharedSecret) == Low
```

---

## 6. Shared authorization contract

```text
AuthorizationRequest {
  principal_id, agent_id?,
  action,                 // enum / string
  scope?,                 // skill or fleet op
  fleet_id?,
  target_agent_id?,       // A2A
}

AuthorizationDecision {
  allowed: bool,
  reason: DenialReason,
  principal_id, agent_id?,
  fleet_id?, fleet_revision?,
  identity_revision?,
  assurance, permissions_checked,
}
```

Live in `coop-domain` (or thin security contracts crate). Hub composes Identity + Registry; Process must **not** reimplement policy — only call Hub or consume a decision from Hub.

### Pipeline (ordered)

```mermaid
flowchart TD
  C[1 Classify request<br/>route / action / fleet-bound?] --> A[2 Authenticate<br/>cred / iss / aud / exp / revoke]
  A --> I[3 Identity resolution<br/>principal + agent map]
  I --> As[4 Assurance evaluation<br/>independent of roles]
  As --> P[5 Scope / permission AuthZ]
  P --> F[6 Fleet AuthZ<br/>state + membership + revision]
  F --> D[7 Dispatch]
  D --> Au[8 Audit decision]
```

**Invariant:** no protected side effect before all applicable checks pass. Classification may run before AuthN (to pick policy) but must not mutate.

### Endpoint matrix (composition with Fleet plan)

| Endpoint | AuthN | Permission + assurance | Fleet |
|----------|-------|------------------------|-------|
| `GET /fleets` | Required | `fleet:read` | No specific membership (list filter by grants) |
| `GET /fleets/{id}` | Required | `fleet:read` | Member **or** explicit admin grant |
| `POST /fleets` | Required | `fleet:create` + High | N/A |
| `PATCH /fleets/{id}` | Required | `fleet:manage` + High | Explicit admin grant |
| `PUT/DELETE …/members/{agent}` | Required | `fleet:member.manage` + High | Explicit admin grant |
| `/a2a` | Required | Skill permission + min assurance | Caller **and** target active co-members |
| `/runs` start | Required | `fleet:run.start` | Active caller membership (or scoped service grant) |
| `/runs` signal | Required | `fleet:run.signal` | Active caller membership |
| `/runs` status | Required | `fleet:run.read` | Active caller membership or admin grant |

**No blanket Service/Admin bypass.** For `/a2a`, Service does not skip co-membership unless an **explicit delegation** grant exists.

---

## 7. Fleet authorization (shared with PLAN_FLEETS)

Hub must use Registry **revision-aware** membership:

- Fleet exists and **Active**  
- Caller active member **or** explicit scoped admin/service grant for that action  
- For A2A: target active member of same fleet  
- Unknown/stale revision → refresh or **503** (fail closed)  

Identity does not store roster; Registry does not validate credentials.

---

## 8. Revocation & consistency

Two independent revocation domains:

| Identity | Fleet |
|----------|-------|
| Principal disabled | Fleet suspended / archived |
| Credential revoked | Member suspended / removed |
| Mapping changed | Revision bump |
| Permission removed | |

```text
AuthorizationVersion {
  identity_revision: u64,
  fleet_revision: Option<u64>,
}
```

| Change | Required behavior |
|--------|-------------------|
| Principal disabled / credential revoked | Reject subsequent AuthN/AuthZ |
| Mapping revoked | Reject agent-scoped ops |
| Permission removed | Reject ops needing it |
| Member / fleet suspended | Reject fleet ops |
| Mutation success | Membership/identity change **visible** to next AuthZ before response completes (strong) |
| Redis / Identity unavailable | **No fail-open** |
| AuthZ timing | At **operation** boundary — not only at connect |

### Temporal

```text
AuthN (request) → AuthZ (this signal/start/status) → Temporal op
```

- Suspend membership: new signals/starts denied; execution continues per fleet lifecycle  
- Persist attribution, not grants:

```text
RunSecurityMetadata {
  fleet_id,
  initiated_by_principal,
  initiated_by_agent?,
  authorization_revision,  // audit only — not a permanent grant
}
```

Process must not be reachable via a route that bypasses Hub policy.

---

## 9. Harden AuthN entry points

Order when identities agree: mTLS (trusted path) → JWT → shared secret. Conflicting identities → reject.

### mTLS proxy headers

1. Only trusted reverse proxies may inject client-cert identity headers  
2. Gateway strips/rejects client-supplied copies of those headers  
3. Proxy→gateway link authenticated  
4. Cert identity mapped through Identity directory  
5. Expiry / revocation per policy  

### JWT

Validate alg allow-list, signature, iss, aud, exp/nbf, subject, purpose; key rotation; short-lived or revocation story; do not treat role claims as permanent if permissions can change in directory.

### Shared secrets

Hash at rest; rotation/revocation; explicit credential scopes; bind to canonical principal; never log values.

### Step-up (P2)

Min assurance lives on **scope/policy**, not scattered in handlers (table in §5).

---

## 10. Denial model

```text
enum DenialReason {
  Unauthenticated,
  PrincipalDisabled,
  CredentialInvalid,
  IdentityMappingMissing,
  PermissionDenied,
  AssuranceInsufficient,
  FleetNotFound,
  FleetSuspended,
  NotFleetMember,
  TargetNotFleetMember,
  StaleAuthorizationState,
}
```

| Condition | HTTP |
|-----------|------|
| Missing/invalid AuthN | 401 |
| Permission / assurance / non-member / suspended | 403 |
| Missing fleet | **403** (consistent; avoid enumeration) *or* document 404 everywhere — pick one in impl |
| Auth dependency down | 503 |
| Stale `If-Match` | 409 / 412 |

Log precise `DenialReason` + revisions + correlation id.

---

## 11. Ownership

| BC | Owns | Must not own |
|----|------|--------------|
| **Identity** | Principals, credentials, AuthN, agent mapping, roles, permissions, assurance | Fleet roster |
| **Registry** | Fleet identity, membership, fleet revision | Credential validation |
| **Hub / Routing** | Pipeline composition, A2A + runs enforcement | Second Identity or Fleet DB |
| **Process** | Temporal execution, run metadata | Independent membership / AuthZ |

Shared decision types in `coop-domain` (or contracts crate) — **one** policy implementation path.

```mermaid
flowchart TB
  ID[Identity<br/>principal · creds · map · permissions · assurance]
  REG[Registry<br/>fleet · members · revision]
  POL[Scope policy<br/>permission + min assurance]
  HUB[Hub composition]
  OUT[Dispatch A2A / Process]
  AUD[Audit]

  ID --> HUB
  REG --> HUB
  POL --> HUB
  HUB -->|all checks pass| OUT
  HUB --> AUD
```

---

## 12. CI security invariants

| Invariant | Expect |
|-----------|--------|
| Roles do not raise assurance | Admin + SharedSecret → assurance Low |
| Proof does not raise authority | Reader + mTLS cannot `fleet:manage` |
| No blanket Service bypass | Service without grant → deny |
| Authoritative mapping | Forged body agent_id ignored / rejected |
| Missing agent mapping | Agent-scoped op denied |
| Bad JWT aud / untrusted proxy header | AuthN reject |
| Revoked credential / disabled principal | Reject |
| Empty / suspended fleet or member | Deny |
| Foreign fleet co-membership | Deny |
| Stale revision / Redis down | Fail closed |
| Signal after member revoke | Deny |
| Workflow after revoke | Continues per lifecycle; new ops denied |
| Process bypass route | Must not exist |

Property tests: `permissions(reader) == permissions(reader_mtls)`; `assurance(admin_secret) == Low`.

---

## 13. Implementation increments

| # | Increment | Outcome |
|---|-----------|---------|
| **1** | Refactor `coop-identity`: authority vs assurance; authoritative agent mapping; `AuthenticationEvidence` | Correct math; no silent privilege from proof |
| **2** | Shared `AuthorizationRequest`/`Decision`; Hub (+ Process via Hub) compose; **remove** blanket Admin/Service bypass; fleet scopes | One pipeline |
| **3** | Registry revision-aware Fleet checks; strong revocation; denial reasons; full invariant tests | Matches PLAN_FLEETS |
| **4** | Identity admin HTTP — create/update principal + mint/revoke API keys | [PLAN_IDENTITY_PROVISION.md](./PLAN_IDENTITY_PROVISION.md) |

Evolutionary — not a greenfield AuthN rewrite.

---

## 14. Decisions (closed)

| # | Decision | Choice |
|---|----------|--------|
| 1 | TrustScore | Split → **AssuranceLevel** + permissions; stop role×proof “trust” |
| 2 | SharedSecret | Always Low assurance |
| 3 | mTLS High | Only after validation + directory binding |
| 4 | Agent mapping | Identity-owned; body never authoritative |
| 5 | Service/Admin | Explicit scoped grants only |
| 6 | Pipeline | Classify → AuthN → identity → assurance → permission → fleet → dispatch → audit |
| 7 | Process | All run ops through Hub policy |
| 8 | Revocation | Strong; fail closed; AuthZ at operation time |
| 9 | Contract | Shared with PLAN_FLEETS |

### Still open (narrow)

| Topic | Options |
|-------|---------|
| Service scope encoding | Fleet-bound key vs allow-list on credential |
| Signal actor | Must equal caller agent_id vs explicit Service delegation grant |
| Missing fleet HTTP | Always 403 vs always 404 |
| OIDC High vs Medium | Based on ACR / auth_time policy |

---

## 15. Non-goals

- ABAC / nested policy engines in v1  
- Folding Fleet into Assurance or permissions  
- Lindle/MAS as Identity principals  
- Permanent AuthZ from workflow metadata  
- Requiring a2a-rust for AuthN  
- Silent multi-credential identity merge  

---

## 16. Priority changelog (vs previous draft)

| Pri | Change |
|-----|--------|
| P0 | Separate authority vs assurance |
| P0 | Authoritative principal→agent mapping |
| P0 | Remove blanket Admin/Service bypass |
| P0 | Shared ordered AuthZ pipeline + decision contract |
| P0 | Fleet revision-aware membership |
| P0 | Protect all Process run operations |
| P1 | Harden proxy headers / JWT / secrets |
| P1 | Strong revocation guarantees |
| P1 | Explicit permission model |
| P1 | Structured denial + audit |
| P2 | Step-up / freshness |
| P2 | A2A protocol identity research (separate) |
