import { MUSE_CONNECTOR_PROMPT, MUSE_MCP_URL } from "@/lib/muse/prompt";

/** Kamille's MCP endpoint. Every connector client talks to the same server. */
export const KAMILLE_MCP_URL = MUSE_MCP_URL;

/**
 * Grok Bot has no settings field for MCP servers: you ask it in chat to add
 * a custom server, and it posts a connect card that runs OAuth. Saying
 * "custom MCP server" keeps it from installing a marketplace plugin instead.
 */
export const GROK_BOT_CONNECTOR_PROMPT = `Add a custom MCP server called Kamille at ${KAMILLE_MCP_URL}. It is a server that speaks Streamable HTTP and signs in with OAuth, so don't ask me for an API key. Post the connect card so I can authorize it, then call whoami to check the connection.`;

/**
 * An app that can connect to Kamille's MCP server, either by signing in
 * with OAuth or with a connector token. The settings page renders one entry
 * per client, so supporting a new assistant means adding an entry here.
 */
export type ConnectorClient = {
  /** Stable id, used for the picker value. */
  id: string;
  /** Shown in the picker and used as the default token label. */
  name: string;
  /** One line under the setup card's title. */
  setupHint: string;
  /** Text the user pastes into the client to set the connector up. */
  setupPrompt?: string;
  /** The client signs in with OAuth, so no token is needed. */
  signsIn?: boolean;
};

export const CONNECTOR_CLIENTS: readonly ConnectorClient[] = [
  {
    id: "muse",
    name: "Muse",
    setupHint:
      "Paste this into Muse chat. When Muse asks for the token, use its secure credential prompt.",
    setupPrompt: MUSE_CONNECTOR_PROMPT,
  },
  {
    id: "claude",
    name: "Claude",
    setupHint:
      "Add a custom connector in Claude with the server URL above. Claude opens Kamille so you can sign in and approve it. No token needed.",
    signsIn: true,
  },
  {
    id: "chatgpt",
    name: "ChatGPT",
    setupHint:
      "Add a custom connector in ChatGPT with the server URL above and OAuth sign-in. ChatGPT opens Kamille so you can sign in and approve it. No token needed.",
    signsIn: true,
  },
  {
    id: "grok-bot",
    name: "Grok Bot",
    setupHint:
      "Grok Bot adds servers from chat, not settings. Paste this into a Grok Bot chat, confirm the server, then press Authorize on the card it posts. Kamille opens so you can sign in and approve it. No token needed.",
    setupPrompt: GROK_BOT_CONNECTOR_PROMPT,
    signsIn: true,
  },
];
