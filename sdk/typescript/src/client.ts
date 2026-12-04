export interface VibeOptions {
  baseUrl: string;
  token: string;
  fetchImpl?: typeof fetch;
}

export class VibeApiError extends Error {
  status: number;
  code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = "VibeApiError";
    this.status = status;
    this.code = code;
  }
}

export interface Session {
  id: string;
  title: string;
  model: string;
  messages: Array<{ role: string; content: string }>;
}

export interface SseEvent {
  type: string;
  data: unknown;
}

/** Split a growing SSE buffer into complete events and the remainder. */
export function parseSseBuffer(buffer: string): { events: SseEvent[]; rest: string } {
  const events: SseEvent[] = [];
  let rest = buffer;
  for (;;) {
    const boundary = rest.indexOf("\n\n");
    if (boundary === -1) break;
    const block = rest.slice(0, boundary);
    rest = rest.slice(boundary + 2);
    let type = "message";
    const dataLines: string[] = [];
    for (const line of block.split("\n")) {
      if (line.startsWith("event:")) type = line.slice(6).trim();
      else if (line.startsWith("data:")) dataLines.push(line.slice(5).trim());
    }
    if (dataLines.length === 0) continue;
    const raw = dataLines.join("\n");
    let data: unknown = raw;
    try {
      data = JSON.parse(raw);
    } catch {
      // keep raw text
    }
    events.push({ type, data });
  }
  return { events, rest };
}

export class VibeClient {
  private readonly baseUrl: string;
  private readonly token: string;
  private readonly fetchImpl: typeof fetch;

  constructor(options: VibeOptions) {
    this.baseUrl = options.baseUrl.replace(/\/$/, "");
    this.token = options.token;
    this.fetchImpl = options.fetchImpl ?? fetch;
  }

  private headers(): Record<string, string> {
    return {
      "content-type": "application/json",
      authorization: `Bearer ${this.token}`,
    };
  }

  private async request<T>(method: string, path: string, body?: unknown): Promise<T> {
    const response = await this.fetchImpl(this.baseUrl + path, {
      method,
      headers: this.headers(),
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await response.text();
    if (!response.ok) {
      let code = "http_error";
      let message = text;
      try {
        const parsed = JSON.parse(text);
        code = parsed?.error?.code ?? code;
        message = parsed?.error?.message ?? message;
      } catch {
        // keep raw body
      }
      throw new VibeApiError(response.status, code, message);
    }
    return (text ? JSON.parse(text) : {}) as T;
  }

  readonly sessions = {
    list: () => this.request<{ sessions: Session[] }>("GET", "/api/sessions"),
    create: (body: Record<string, unknown> = {}) =>
      this.request<{ id: string }>("POST", "/api/sessions", body),
    get: (id: string) => this.request<Session>("GET", `/api/sessions/${id}`),
    delete: (id: string) => this.request<{ deleted: string }>("DELETE", `/api/sessions/${id}`),
  };

  readonly messages = {
    send: (id: string, content: string) =>
      this.request<{ content: string }>("POST", `/api/sessions/${id}/messages`, { content }),
    stream: (id: string, prompt: string) =>
      this.stream(`/api/sessions/${id}/stream?prompt=${encodeURIComponent(prompt)}`),
  };

  readonly models = {
    list: () => this.request<{ models: unknown[] }>("GET", "/api/models"),
  };

  readonly tools = {
    list: () => this.request<{ tools: unknown[] }>("GET", "/api/tools"),
  };

  /** Yield parsed server-sent events from a GET endpoint. */
  async *stream(path: string): AsyncGenerator<SseEvent> {
    const response = await this.fetchImpl(this.baseUrl + path, {
      method: "GET",
      headers: { authorization: `Bearer ${this.token}` },
    });
    if (!response.ok) {
      throw new VibeApiError(response.status, "stream_error", await response.text());
    }
    const reader = response.body?.getReader();
    if (!reader) throw new VibeApiError(0, "stream_error", "response has no body");
    const decoder = new TextDecoder();
    let buffer = "";
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const { events, rest } = parseSseBuffer(buffer);
      buffer = rest;
      for (const event of events) yield event;
    }
    const { events } = parseSseBuffer(buffer + "\n\n");
    for (const event of events) yield event;
  }
}
