// Reads shared with peer agent sites through the action bridge.
import { trustedHtml } from '../runtime/trusted-types.js'

class BridgeActions {
  // Public hub facts only — safe for any caller.
  static EVERY_SITE = ['*']

  static PAGE = new URL('../index.html', import.meta.url).href

  static registerActions(actions) {
    actions.register(BridgeActions.getHubStateAction())
  }

  static getHubStateAction() {
    return {
      name: 'get_hub_state',
      description:
        'Read public Coop hub facts: brand, endpoints, skills, connect kinds, docs links. Changes nothing. Does not return visitor probe cache.',
      effect: 'read',
      availability: 'bridge',
      callerOrigins: BridgeActions.EVERY_SITE,
      inputSchema: {
        type: 'object',
        properties: {},
        additionalProperties: false,
      },
      execute: BridgeActions.getHubState,
    }
  }

  static async getHubState() {
    const page = await BridgeActions.readPage(BridgeActions.PAGE)
    const brand =
      page.querySelector('h1')?.textContent.trim() || 'Coop'
    const tagline =
      page.querySelector('.tagline')?.textContent.trim() ||
      'A2A auth hub for the open agentic web.'
    return {
      brand,
      tagline,
      github: 'https://github.com/PiotrZak/coop',
      endpoints: [
        'GET /.well-known/agent.json',
        'GET /health',
        'GET /ready',
        'POST /agents/connect',
        'POST /a2a',
      ],
      connectKinds: ['agents_http', 'mas', 'mcp', 'peer'],
      note: 'Live fleet changes and /a2a invokes need a Coop API key on the gateway; this bridge only shares public facts.',
    }
  }

  static async readPage(url) {
    if (typeof DOMParser === 'undefined') {
      throw new Error('Reading the site page needs a browser.')
    }
    const response = await fetch(url)
    if (!response.ok) {
      throw new Error(`The site page answered ${response.status}.`)
    }
    const page = new DOMParser().parseFromString(
      trustedHtml(await response.text()),
      'text/html',
    )
    const base = page.createElement('base')
    base.href = url
    page.head.prepend(base)
    return page
  }
}

export const registerActions = BridgeActions.registerActions
