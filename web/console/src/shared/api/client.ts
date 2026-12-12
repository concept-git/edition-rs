export class ApiError extends Error {
  status: number;
  problem: Record<string, unknown>;
  constructor(status: number, problem: Record<string, unknown>) {
    super(String(problem.detail || problem.title || `请求失败 (${status})`));
    this.status = status;
    this.problem = problem;
  }
}
export class ApiClient {
  private token: () => string | undefined;
  private expired: () => void;
  private transport: typeof fetch;
  private base: string;
  private received: (value: unknown) => void;
  constructor(
    token: () => string | undefined,
    expired: () => void = () => {},
    transport: typeof fetch = fetch,
    base = "/backend",
    received: (value: unknown) => void = () => {},
  ) {
    this.token = token;
    this.expired = expired;
    this.transport = transport;
    this.base = base;
    this.received = received;
  }
  async request<T>(
    path: string,
    options: {
      method?: string;
      body?: unknown;
      key?: string;
      signal?: AbortSignal;
    } = {},
  ): Promise<T> {
    const method = options.method || "GET";
    const headers = new Headers({ Accept: "application/json" });
    const token = this.token();
    if (token) headers.set("Authorization", `Bearer ${token}`);
    if (method !== "GET")
      headers.set("Idempotency-Key", options.key || crypto.randomUUID());
    if (options.body !== undefined)
      headers.set("Content-Type", "application/json");
    const response = await this.transport(this.base + path, {
      method,
      headers,
      body:
        options.body === undefined ? undefined : JSON.stringify(options.body),
      signal: options.signal,
    });
    const text = await response.text();
    let value: unknown;
    try {
      value = text ? JSON.parse(text) : undefined;
    } catch {
      throw new ApiError(response.status, {
        detail: "服务返回了非 JSON 响应，请检查 API 代理配置。",
      });
    }
    this.received(value);
    if (!response.ok) {
      if (response.status === 401) this.expired();
      throw new ApiError(
        response.status,
        (value || {}) as Record<string, unknown>,
      );
    }
    return value as T;
  }
}
export const segment = (value: string) => encodeURIComponent(value.trim());
