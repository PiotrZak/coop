// Page object shared by the manual UI probes (via React) and website_* actions.
// Keep facts here so the assistant never invents Coop endpoints or skills.

function defaultCoopUrl() {
  if (typeof window !== 'undefined' && window.location?.origin) {
    return window.location.origin
  }
  return 'http://127.0.0.1:7090'
}

export class App {
  static page = {
    version: 0,
    // Same origin as this Coop gateway (WAW site + A2A API).
    coopUrl: defaultCoopUrl(),
    lastProbes: null,

    getState() {
      return {
        version: this.version,
        brand: 'Coop',
        tagline: 'A2A auth hub for the open agentic web.',
        coopUrl: this.coopUrl,
        docs: {
          github: 'https://github.com/PiotrZak/coop',
          wawSpec:
            'https://github.com/cognizant-ai-labs/agentic-web/blob/main/docs/worldwide_agentic_web_mvp_spec.md',
          agentCard: new URL('./.well-known/agent.json', import.meta.url).href,
          agentManifest: new URL('./agent-manifest.json', import.meta.url).href,
          network: new URL('./coop_hub.network.json', import.meta.url).href,
        },
        hub: {
          owns: [
            'AuthN / assurance / RBAC',
            'Fleet roster (systems-only)',
            'Skill → adapter dispatch (one hop)',
            'Thin HTTP / MCP / peer adapters',
          ],
          doesNotOwn: [
            'Deal / RFQ / contract truth (Lindle)',
            'Durable multi-day waits (Temporal worker)',
            'LangGraph / LLM reasoning inside the gateway',
          ],
          endpoints: [
            'GET /.well-known/agent.json',
            'GET /health',
            'GET /ready',
            'GET /whoami',
            'POST /agents/connect',
            'POST /a2a',
            'GET|POST /fleets',
          ],
          connectKinds: ['agents_http', 'mas', 'mcp', 'peer'],
          skills: [
            'agent.register — register an adapter on a fleet',
            'message.send — authenticated A2A message/send hop',
            'fleet.manage — fleet roster membership',
          ],
        },
        cannotDo: [
          'Mint API keys for visitors from this page',
          'Invoke live /a2a without a Coop API key',
          'Change production fleet membership from the browser assistant',
          'Payments or settlement',
          'Run the Rust gateway inside the browser',
        ],
        lastProbes: this.lastProbes,
      }
    },

    async refreshProbes() {
      const base = this.coopUrl.replace(/\/$/, '')
      const load = async (path) => {
        try {
          const res = await fetch(`${base}${path}`, {
            headers: { Accept: 'application/json' },
          })
          const text = await res.text()
          let body = text
          try {
            body = JSON.parse(text)
          } catch {
            /* keep text */
          }
          return { ok: res.ok, http: res.status, body }
        } catch (error) {
          return {
            ok: false,
            error: error instanceof Error ? error.message : 'request failed',
          }
        }
      }
      const [health, ready] = await Promise.all([
        load('/health'),
        load('/ready'),
      ])
      this.lastProbes = {
        checkedAt: new Date().toISOString(),
        coopUrl: base,
        health,
        ready,
      }
      this.version += 1
      return this.getState()
    },

    connectSnippet(kind = 'mcp') {
      const allowed = ['agents_http', 'mas', 'mcp', 'peer']
      if (!allowed.includes(kind)) {
        return {
          ok: false,
          reason: `Unknown kind "${kind}". Use one of: ${allowed.join(', ')}.`,
          field: 'kind',
        }
      }
      const base = this.coopUrl.replace(/\/$/, '')
      const bodies = {
        agents_http: `{
  "kind": "agents_http",
  "base_url": "https://agents.example",
  "auth_secret": "…",
  "fleet_id": "procurement"
}`,
        mas: `{
  "kind": "mas",
  "base_url": "https://mas.example",
  "auth_secret": "…",
  "fleet_id": "procurement"
}`,
        mcp: `{
  "kind": "mcp",
  "id": "mcp-example",
  "base_url": "https://example.com/mcp",
  "auth_secret": "",
  "fleet_id": "procurement"
}`,
        peer: `{
  "kind": "peer",
  "base_url": "https://peer.example",
  "auth_secret": "…",
  "fleet_id": "procurement"
}`,
      }
      return {
        ok: true,
        kind,
        curl: `curl -sS -X POST "${base}/agents/connect" \\
  -H "Authorization: Bearer $COOP_API_KEY" \\
  -H "Content-Type: application/json" \\
  -d '${bodies[kind].replace(/\n/g, '\n  ')}'`,
        note: 'Needs a Service/Admin key with agent:register. This page cannot mint keys.',
      }
    },
  }
}
