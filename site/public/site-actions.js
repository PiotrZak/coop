// Registers Coop page operations as website_* tools for the browser runtime.
import { App } from './page.js'

class SiteActions {
  static registerActions(actions) {
    actions.register(SiteActions.getHubStateAction())
    actions.register(SiteActions.refreshProbesAction())
    actions.register(SiteActions.connectSnippetAction())
  }

  static getHubStateAction() {
    return {
      name: 'get_hub_state',
      description:
        'Read Coop hub facts on this page: endpoints, skills, connect kinds, what the hub owns vs does not own, limits, docs links, and the latest probe results if any. Call before answering about Coop architecture or status.',
      effect: 'read',
      inputSchema: {
        type: 'object',
        properties: {},
        additionalProperties: false,
      },
      execute: SiteActions.getHubState,
    }
  }

  static getHubState() {
    return App.page.getState()
  }

  static refreshProbesAction() {
    return {
      name: 'refresh_probes',
      description:
        'Fetch live GET /health and GET /ready from the published Coop gateway URL and store the results on this page. Call when the visitor asks whether Coop is up. Returns updated hub state including lastProbes.',
      effect: 'write',
      inputSchema: {
        type: 'object',
        properties: {},
        additionalProperties: false,
      },
      execute: SiteActions.refreshProbes,
    }
  }

  static refreshProbes() {
    return App.page.refreshProbes()
  }

  static connectSnippetAction() {
    return {
      name: 'connect_snippet',
      description:
        'Return a curl example for POST /agents/connect for one kind: agents_http, mas, mcp, or peer. Does not call the gateway. Use after website_get_hub_state when the visitor asks how to register an adapter.',
      effect: 'read',
      inputSchema: {
        type: 'object',
        additionalProperties: false,
        required: ['kind'],
        properties: {
          kind: {
            type: 'string',
            enum: ['agents_http', 'mas', 'mcp', 'peer'],
            description: 'Adapter kind to illustrate.',
          },
        },
      },
      execute: SiteActions.connectSnippet,
    }
  }

  static connectSnippet(args) {
    return App.page.connectSnippet(args.kind)
  }
}

export const registerActions = SiteActions.registerActions
