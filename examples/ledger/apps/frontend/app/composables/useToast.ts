import { asApiError } from './useApi'

export interface Toast {
  id: number
  kind: 'success' | 'error'
  message: string
}

let nextId = 1

/** App-wide notifications, rendered by `<AppToasts>`. */
export function useToast() {
  const toasts = useState<Toast[]>('toasts', () => [])

  function dismiss(id: number) {
    toasts.value = toasts.value.filter((toast) => toast.id !== id)
  }

  function push(kind: Toast['kind'], message: string) {
    const id = nextId++
    toasts.value = [...toasts.value, { id, kind, message }]
    setTimeout(() => dismiss(id), kind === 'error' ? 6000 : 3500)
  }

  return {
    toasts,
    dismiss,
    success: (message: string) => push('success', message),
    error: (message: string) => push('error', message),
  }
}

/** A user-facing sentence for a failed request; `fallback` covers what the caller expects. */
export function errorMessage(err: unknown, fallback: string): string {
  const api = asApiError(err)
  if (!api) return fallback
  if (api.status === 0 || api.status === 502 || api.status === 503 || api.status === 504) {
    return '無法連線到 API：請確認後端已啟動（examples/ledger/apps/backend 執行 cargo run）'
  }
  if (api.status >= 500) return '伺服器發生錯誤，請稍後再試'
  return fallback
}
