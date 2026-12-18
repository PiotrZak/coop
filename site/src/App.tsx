import { ArchitectureDiagram } from './Diagrams'
import { Probes } from './Probes'
import './App.css'

const GITHUB = 'https://github.com/PiotrZak/coop'
const CHALLENGE =
  'https://cognizant-agenticweb.devpost.com/?utm_source=devpost&utm_medium=discord&utm_campaign=agenticweb26'
const SPEC =
  'https://github.com/cognizant-ai-labs/agentic-web/blob/main/docs/worldwide_agentic_web_mvp_spec.md'
const AGENT_CARD = '/.well-known/agent.json'
const MANIFEST = './agent-manifest.json'

const SPEC_ROWS = [
  [
    'Portable network',
    'Resolved HOCON / JSON network artifact',
    'coop_hub.network.json',
  ],
  [
    'Browser execution',
    'JS runtime in the visitor browser',
    'runtime/ + Ask Coop',
  ],
  [
    'Pluggable inference',
    'Default router + visitor BYOK',
    'Otari default · BYOK in settings',
  ],
  [
    'Web publication',
    'Manifest, peer links, CORS',
    'agent-manifest.json · links.json',
  ],
  [
    'Trust boundary',
    'Consent + private-context limits',
    'Runtime consent · closed peers',
  ],
] as const

export default function App() {
  return (
    <div className="page">
      <header className="nav">
        <nav>
          <a href="#assistant">Assistant</a>
          <a href="#spec">Spec</a>
          <a href={MANIFEST}>Manifest</a>
          <a href={AGENT_CARD}>Agent Card</a>
          <a className="nav-cta" href={GITHUB} target="_blank" rel="noreferrer">
            GitHub
          </a>
        </nav>
      </header>

      <main>
        <section className="hero">
          <div className="hero-copy">
            <h1>Coop</h1>
            <p className="tagline">A2A auth hub for the open agentic web.</p>
          </div>
          <Probes />
        </section>

        <section className="architecture">
          <h2>Architecture</h2>
          <p>Authenticate once. Register an adapter. Route one skill hop.</p>
          <div className="diagram-frame-wrap">
            <ArchitectureDiagram />
          </div>
        </section>

        <section id="spec" className="spec">
          <div className="spec-head">
            <div>
              <h2>Specification</h2>
              <p>Worldwide Agentic Web — MVP Profile 0.3</p>
            </div>
            <a href={SPEC} target="_blank" rel="noreferrer">
              Full document →
            </a>
          </div>
          <table>
            <thead>
              <tr>
                <th>Capability</th>
                <th>Minimum</th>
                <th>Coop</th>
              </tr>
            </thead>
            <tbody>
              {SPEC_ROWS.map(([name, req, status]) => (
                <tr key={name}>
                  <td>{name}</td>
                  <td>{req}</td>
                  <td>{status}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      </main>

      <footer>
        <span>Coop</span>
        <a href={CHALLENGE} target="_blank" rel="noreferrer">
          Open Agentic Web Challenge
        </a>
      </footer>
    </div>
  )
}
