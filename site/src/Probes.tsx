import { useEffect, useState } from 'react'

export const COOP_URL =
  (import.meta.env.VITE_COOP_URL as string | undefined)?.replace(/\/$/, '') ||
  'https://coop-a2a-ukddwnxkhq-lm.a.run.app'

type ProbeState = {
  status: 'loading' | 'ok' | 'error'
  http?: number
  body?: unknown
  error?: string
}

async function fetchProbe(path: string): Promise<ProbeState> {
  try {
    const res = await fetch(`${COOP_URL}${path}`, {
      headers: { Accept: 'application/json' },
    })
    const text = await res.text()
    let body: unknown = text
    try {
      body = JSON.parse(text)
    } catch {
      /* keep text */
    }
    return {
      status: res.ok ? 'ok' : 'error',
      http: res.status,
      body,
    }
  } catch (e) {
    return {
      status: 'error',
      error: e instanceof Error ? e.message : 'request failed',
    }
  }
}

function statusText(state: ProbeState) {
  if (state.status === 'loading') return 'checking…'
  if (state.status === 'ok') return `ok · ${state.http ?? 200}`
  return state.http != null ? `fail · ${state.http}` : 'unreachable'
}

function ProbeAccordion({
  path,
  label,
  state,
}: {
  path: string
  label: string
  state: ProbeState
}) {
  const href = `${COOP_URL}${path}`
  const pretty =
    state.body !== undefined
      ? JSON.stringify(state.body, null, 2)
      : state.error || '…'

  return (
    <details className={`probe probe-${state.status}`}>
      <summary>
        <span className="probe-dot" aria-hidden="true" />
        <span className="probe-summary">
          <code>GET {path}</code>
          <span className="probe-label">
            {label} · {statusText(state)}
          </span>
        </span>
        <span className="probe-chevron" aria-hidden="true">
          ▾
        </span>
      </summary>
      <div className="probe-body">
        <a className="probe-open" href={href} target="_blank" rel="noreferrer">
          Open {path} ↗
        </a>
        <pre>{pretty}</pre>
      </div>
    </details>
  )
}

function ConnectAccordion() {
  return (
    <details className="probe probe-connect">
      <summary>
        <span className="probe-dot connect-dot" aria-hidden="true" />
        <span className="probe-summary">
          <code>POST /agents/connect</code>
          <span className="probe-label">
            Register an agent or MCP on a fleet
          </span>
        </span>
        <span className="probe-chevron" aria-hidden="true">
          ▾
        </span>
      </summary>
      <div className="probe-body">
        <p className="probe-hint">
          Service/Admin key with <code>agent:register</code>. Kinds:{' '}
          <code>agents_http</code> · <code>mas</code> · <code>mcp</code> ·{' '}
          <code>peer</code>
        </p>
        <pre>{`# Agent (agents-http)
curl -sS -X POST "${COOP_URL}/agents/connect" \\
  -H "Authorization: Bearer $COOP_API_KEY" \\
  -H "Content-Type: application/json" \\
  -d '{
    "kind": "agents_http",
    "base_url": "https://agents.example",
    "auth_secret": "…",
    "fleet_id": "procurement"
  }'

# MCP
curl -sS -X POST "${COOP_URL}/agents/connect" \\
  -H "Authorization: Bearer $COOP_API_KEY" \\
  -H "Content-Type: application/json" \\
  -d '{
    "kind": "mcp",
    "id": "mcp-example",
    "base_url": "https://example.com/mcp",
    "auth_secret": "",
    "fleet_id": "procurement"
  }'`}</pre>
      </div>
    </details>
  )
}

export function Probes() {
  const [health, setHealth] = useState<ProbeState>({ status: 'loading' })
  const [ready, setReady] = useState<ProbeState>({ status: 'loading' })

  useEffect(() => {
    let alive = true
    const load = async () => {
      const [h, r] = await Promise.all([
        fetchProbe('/health'),
        fetchProbe('/ready'),
      ])
      if (!alive) return
      setHealth(h)
      setReady(r)
    }
    void load()
    const id = window.setInterval(load, 15000)
    return () => {
      alive = false
      window.clearInterval(id)
    }
  }, [])

  return (
    <div className="probes-wrap">
      <p className="probes-url mono">
        Live from{' '}
        <a href={COOP_URL} target="_blank" rel="noreferrer">
          {COOP_URL}
        </a>
      </p>
      <div className="probes">
        <ProbeAccordion path="/health" label="Liveness" state={health} />
        <ProbeAccordion path="/ready" label="Readiness" state={ready} />
        <ConnectAccordion />
      </div>
    </div>
  )
}
