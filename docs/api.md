# Server API

No account, no data and no state yet: Phase 0 proves the connection.

| Request | Answer |
|---|---|
| `GET /healthz` | `200` while the process runs, for a load balancer |
| `GET /v1/status` | `200` and the JSON below |

```json
{ "service": "mm-api", "version": "0.1.0", "server_time_ms": 1798230752325 }
```

The message is `ServiceStatus` in `crates/domain`, which the server and the app share. A change that breaks an older app gets a new path, `/v2`.
