interface Bridge {
  request: (input: {
    method: 'GET' | 'POST'
    path: string
    contentType?: string
    body?: string
  }) => Promise<{ status: number, body: ArrayBuffer }>
}

declare global {
  interface Window {
    readonly codexProxyPlugin?: Bridge
  }
}

export async function request<T>(path: string, data?: unknown): Promise<T> {
  const bridge = window.codexProxyPlugin
  if (!bridge)
    throw new Error('请在 Codex Proxy 的插件管理页中打开')
  const response = await bridge.request(data === undefined
    ? { path, method: 'GET' }
    : { path, method: 'POST', contentType: 'application/json', body: JSON.stringify(data) })
    .catch(() => { throw new Error(data === undefined ? '无法读取账号，请重新加载' : '未能确认保存结果，请重新加载核对') })
  const result = JSON.parse(new TextDecoder().decode(response.body))
  if (response.status !== 200)
    throw new Error(result.message || '请求失败，请重新加载')
  return result
}
