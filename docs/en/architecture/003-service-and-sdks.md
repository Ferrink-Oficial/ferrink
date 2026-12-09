# ADR 003 · Service, distributed execution, and HTTP SDKs

**English** · [Português (Brasil)](../../pt-BR/architecture/003-service-and-sdks.md) · [Español](../../es/architecture/003-service-and-sdks.md)

**Status:** target API and operations architecture. The [current worker](../worker-protocol.md) serves the local benchmark.

## Context and decision

Long documents require queue control, isolation, and recovery between attempts. Use an asynchronous HTTP API, PostgreSQL for state and a transactional outbox, object storage for inputs and PDFs, a queue that carries references, and supervised rendering. The queue, object store, and executor interfaces define the guarantees that provider adapters must preserve.

| Planned operation | Contract |
|---|---|
| `POST /v1/uploads` | Accepts bytes, records their hash, and returns an immutable reference private to the tenant. The published retention policy applies. The upload identifier participates in the job request hash. |
| `POST /v1/jobs` | Accepts HTML, options, and references to the tenant's uploads. Requires a tenant-scoped idempotency key. Returns `202` and the new job's location. An equivalent retry refers to the same job. Reusing the key for a different request returns `409`. |
| `GET /v1/jobs/{id}` | Returns status, result, or a safe diagnostic. Tells the client when to poll again while work remains pending. |
| `POST /v1/jobs/{id}/cancel` | Requests cancellation and returns the resulting status. Repeated requests are idempotent. The first committed terminal transition wins. |
| `GET /v1/jobs/{id}/pdf` | Returns the published PDF to the authorized tenant as `application/pdf`. The contract distinguishes pending, failed, and expired results. |

OpenAPI 3.1.1 defines the HTTP contract. Request errors use RFC 9457 with an application error code and correlation ID. Authenticate before authorizing and derive the tenant from the verified identity. Verify upload ownership and freeze inputs during admission. Job and upload IDs are opaque. PDF downloads use `Cache-Control: private, no-store`, `Content-Disposition: attachment`, and `X-Content-Type-Options: nosniff`. Public diagnostics omit internal paths, secrets, and submitted content. IDs belonging to other tenants receive the same response as missing IDs. Enforce size, deadline, concurrency, and retention limits under the versioned contract.

## Flow and recovery

1. Canonicalize the client request before resolving defaults. In one transaction, admit the job with its outbox event and record the tenant-scoped unique key and canonical hash. Concurrent requests converge on the winning record. Its immutable specification pins hashes, options, template, fonts, policy, and eligible engines. Protect uploads from garbage collection during admission and for as long as jobs reference them. Keep the key for at least the job retention period. Publish both periods and allow new admission after the key expires.
2. The dispatcher leases outbox events and sends queue references at or after their scheduled time. Messages carry a scheduling generation. The supervisor acknowledges stale generations without starting a retry early. Mark outbox events after broker confirmation and expect redelivery. Coordinate reconciler replicas and run them independently of the queue. A duplicate under an active lease may be acknowledged because the reconciler reschedules expired leases transactionally through the outbox. Acknowledge terminal redeliveries without publishing again.
3. The supervisor acquires a lease for the attempt and sends authorized bytes and options to a fresh rendering sandbox. Each attempt runs without credentials, disks shared with other jobs, or direct access to databases, queues, object storage, and identity endpoints. Enforce CPU, memory, time, process, and output limits outside the renderer. Delegated engines use the same boundary. If a later phase allows network resources, a resolver outside the sandbox applies explicit policy and verifies destinations after DNS resolution and on each redirect. Deny local, private, and link-local destinations by default.
4. The supervisor conditionally writes the PDF under a private tenant/job/attempt key. The conditional transition to success publishes the reference, hash, and size. Only the current leased attempt can publish. Collect abandoned outputs after verifying that no published reference reaches them and that their attempt can no longer publish.
5. Jobs move from pending to running and then to success, failure, or cancellation. Committed cancellation revokes the lease, signals the supervisor, and forces sandbox termination within the configured cancellation limit. Transient failures may return to pending with backoff. Persist the retry and its outbox event together, within the attempt budget and overall deadline. Acknowledge after persisting a terminal transition or retry, or identifying a duplicate covered by reconciliation. Reconcile the dead-letter queue with durable state.
6. Enforce tenant quotas, backpressure, and fair scheduling. Separate classes of work when queue measurements justify it. Route Rust to templates with demonstrated coverage and passing gates, WeasyPrint to approved paged CSS templates, and Chromium to approved templates that require JavaScript or browser printing. Explicit policy controls fallback. Record the cause, engine, version, and cost, and schedule a new attempt in an eligible pool within the original budget and deadline. Record queue age, stage latency, attempts, and resource use. Keep document content out of telemetry.

## Reference provider and SDKs

Use managed PostgreSQL for state, Azure Blob Storage for inputs and PDFs, Azure Service Bus with Peek-Lock for the queue, and Azure Container Apps for the service control plane. Give managed identities only to components with authorized infrastructure access. Run the dispatcher and reconciler continuously or from a trigger independent of the render queue. The rendering adapter provides a fresh sandbox for each attempt, separate from any runtime with managed identity. Use qualified isolated sessions or a dedicated executor if the managed platform cannot demonstrate the required controls. resilience and production qualifies the choice with negative tests for access to identities, network, disks, and other jobs. The reference local deployment exercises the same adapter contracts. Supporting another provider requires evidence from those tests.

The remote SDKs for Rust, Python, JavaScript/TypeScript, Java, Go, and .NET ship separately from native bindings. C integrates through the documented HTTP API. Generate transport from OpenAPI with a pinned generator. Offer idiomatic APIs for submission, waiting with a deadline, cancellation, and download. Retry submission with the same key and request. Preserve service error codes and expose credential and deadline configuration. Test every SDK against the same service and version matrix.

## Alternatives and consequences

A synchronous API would simplify the first client and tie long jobs to open connections. A broker alone would make it harder to recover public state and coordinate publication with cancellation. The chosen model needs reconciliation, garbage collection, and failure tests across boundaries. Cover duplicate delivery, crashes before and after object writes, expired leases, cancellation races, stale attempts, and lost acknowledgments.

References: [OpenAPI 3.1.1](https://spec.openapis.org/oas/v3.1.1.html), [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457.html), [managed identity in Container Apps](https://learn.microsoft.com/azure/container-apps/managed-identity), [Azure Service Bus delivery and locks](https://learn.microsoft.com/azure/service-bus-messaging/message-transfers-locks-settlement).
