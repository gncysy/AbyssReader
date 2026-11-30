// ============================================
// URL 解析 — 对齐 Legado AnalyzeUrl + NetworkUtils
// ============================================

import { getJsRuntime } from '../parser/js-executor.js'
import type { UrlAnalysis, EngineBookSource, EngineBook, EngineChapter } from '../types.js'

const PAGE_PATTERN = /<(.*?)>/g
const PARAM_PATTERN = /\s*,\s*(?=\{)/

export interface UrlOption {
  method?: string
  charset?: string
  headers?: Record<string, string>
  body?: string | null
  origin?: string
  retry?: number
  type?: string
  webView?: boolean | string
  webJs?: string
  dnsIp?: string
  js?: string
  bodyJs?: string
  serverID?: number
  webViewDelayTime?: number
}

/**
 * 检查 URL 的 host 部分是否含非法字符（中文、空格、控制字符、& = 等）。
 * 对齐 Java java.net.URL 对非法 host 抛异常的行为。
 * JS 的 new URL 会做 IDNA 编码，不抛异常，导致错误域名。
 */
function hasIllegalHost(url: string): boolean {
  if (!url) return false
  const m = /^[a-z][a-z0-9+.-]*:\/\/([^/?#]*)/i.exec(url)
  if (!m) return false
  const hostPort = m[1] || ''
  // eslint-disable-next-line no-control-regex
  if (/[^\x00-\x7F]/.test(hostPort)) return true
  // eslint-disable-next-line no-control-regex
  if (/[\s\x00-\x1F\x7F]/.test(hostPort)) return true
  if (/[&=]/.test(hostPort)) return true
  return false
}

function formatJsValue(val: unknown): string {
  if (val === null || val === undefined) return ''
  if (typeof val === 'string') return val
  if (typeof val === 'number' && Number.isInteger(val)) return String(val)
  if (typeof val === 'boolean') return String(val)
  if (typeof val === 'object') {
    try {
      return JSON.stringify(val)
    } catch {
      return ''
    }
  }
  return String(val)
}

export function resolveUrl(url: string, baseUrl?: string): string {
  if (!baseUrl) return url.trim()

  const relativePathTrim = url.trim()

  if (/^https?:\/\//i.test(relativePathTrim)) {
    // 绝对 URL：host 非法时返回原串（对齐 Java 抛异常后返回原值）
    if (hasIllegalHost(relativePathTrim)) return relativePathTrim
    return relativePathTrim
  }
  if (/^\/\//.test(relativePathTrim)) {
    // 协议相对：host 非法时返回原串
    if (hasIllegalHost('http:' + relativePathTrim)) return relativePathTrim
    return relativePathTrim
  }
  if (/^data:/i.test(relativePathTrim)) return relativePathTrim
  if (relativePathTrim.toLowerCase().startsWith('javascript')) return ''

  const commaIndex = baseUrl.indexOf(',')
  const cleanBase = commaIndex === -1 ? baseUrl.trim() : baseUrl.substring(0, commaIndex).trim()

  if (hasIllegalHost(cleanBase)) {
    // baseUrl 本身非法，返回相对路径原值（避免 new URL 用非法 base）
    return relativePathTrim
  }

  try {
    const result = new URL(relativePathTrim, cleanBase).toString()
    // 拼接后的 host 若非法，返回原串
    if (hasIllegalHost(result)) return relativePathTrim
    return result
  } catch {
    return relativePathTrim
  }
}

export function getBaseUrl(url: string): string | null {
  if (!url) return null
  if (/^https?:\/\//i.test(url)) {
    const index = url.indexOf('/', 9)
    return index === -1 ? url : url.substring(0, index)
  }
  return null
}

export function getSubDomain(url: string): string {
  const baseUrl = getBaseUrl(url) || url
  try {
    const parsed = new URL(baseUrl)
    const host = parsed.hostname

    if (/^\d+\.\d+\.\d+\.\d+$/.test(host)) return host

    const parts = host.split('.')
    if (parts.length <= 2) return host
    const lastTwo = parts.slice(-2).join('.')
    if (parts.length === 3 && parts[0] === 'www') return lastTwo
    if (parts.length === 3) return host
    return lastTwo
  } catch {
    return url
  }
}

export function buildUrl(url: string, baseUrl: string, variables: Record<string, unknown> = {}): string {
  if (!url) return ''
  let result = url
  for (const [key, val] of Object.entries(variables)) {
    if (val === null || val === undefined) continue
    result = result.replace(new RegExp('\\{\\{' + key + '\\}\\}', 'g'), encodeURIComponent(formatJsValue(val)))
  }
  return resolveUrl(result, baseUrl)
}

function parseUrlOption(jsonStr: string): UrlOption | null {
  try {
    return JSON.parse(jsonStr) as UrlOption
  } catch {
    try {
      return JSON.parse(jsonStr.replace(/'/g, '"')) as UrlOption
    } catch {
      return null
    }
  }
}

function encodeQueryNonAscii(url: string): string {
  const queryIdx = url.indexOf('?')
  if (queryIdx === -1) return url
  const base = url.substring(0, queryIdx + 1)
  const query = url.substring(queryIdx + 1)
  const encoded = query.replace(/[^\x00-\x7F%]/g, (ch) => encodeURIComponent(ch))
  return base + encoded
}

export interface AnalyzeUrlOptions {
  baseUrl?: string
  key?: string
  page?: number
  source?: EngineBookSource
  book?: Partial<EngineBook>
  chapter?: Partial<EngineChapter>
  headerMap?: Record<string, string>
  speakText?: string
  speakSpeed?: number
}

export async function analyzeUrl(
  ruleUrl: string,
  options: AnalyzeUrlOptions = {},
): Promise<UrlAnalysis> {
  let baseUrl = options.baseUrl || ''
  PARAM_PATTERN.lastIndex = 0
  const urlMatcher = PARAM_PATTERN.exec(baseUrl)
  if (urlMatcher) baseUrl = baseUrl.substring(0, urlMatcher.index)
  const hashIdx = baseUrl.indexOf('#')
  if (hashIdx !== -1) baseUrl = baseUrl.substring(0, hashIdx)

  const headerMap: Record<string, string> = {}
  if (options.headerMap) Object.assign(headerMap, options.headerMap)

  let ruleUrlProcessed = ruleUrl

  const jsMatcher = /<js>([\s\S]*?)<\/js>|@js:([\s\S]*)/gi
  let jsStart = 0
  let jsResult = ruleUrlProcessed
  let jsMatch: RegExpExecArray | null
  while ((jsMatch = jsMatcher.exec(ruleUrlProcessed)) !== null) {
    if (jsMatch.index > jsStart) {
      const prefix = ruleUrlProcessed.substring(jsStart, jsMatch.index).trim()
      if (prefix) {
        jsResult = prefix.replace(/@result/g, jsResult)
      }
    }
    const jsCode = (jsMatch[2] !== undefined ? jsMatch[2] : jsMatch[1])?.trim() || ''
    if (jsCode) {
      const runtime = getJsRuntime()
      if (runtime) {
        try {
          const r = await runtime.execute(jsCode, {
            result: jsResult,
            baseUrl,
            source: options.source || {},
            book: options.book || {},
            page: options.page || 1,
            key: options.key || '',
            speakText: options.speakText || '',
            speakSpeed: options.speakSpeed || 0,
          })
          if (r !== null && r !== undefined && r !== '') {
            jsResult = formatJsValue(r)
          }
        } catch {
          // ignore
        }
      }
    }
    jsStart = jsMatch.index + jsMatch[0].length
  }
  if (ruleUrlProcessed.length > jsStart) {
    const suffix = ruleUrlProcessed.substring(jsStart).trim()
    if (suffix) {
      jsResult = suffix.replace(/@result/g, jsResult)
    }
  }
  ruleUrlProcessed = jsResult

  if (options.key !== undefined && options.key !== null) {
    ruleUrlProcessed = ruleUrlProcessed.replace(/\{\{key\}\}/g, encodeURIComponent(String(options.key)))
  }
  if (options.page !== undefined && options.page !== null) {
    ruleUrlProcessed = ruleUrlProcessed.replace(/\{\{page\}\}/g, String(options.page))
  }
  if (options.speakText !== undefined && options.speakText !== null) {
    ruleUrlProcessed = ruleUrlProcessed.replace(/\{\{speakText\}\}/g, encodeURIComponent(String(options.speakText)))
  }
  if (options.speakSpeed !== undefined && options.speakSpeed !== null) {
    ruleUrlProcessed = ruleUrlProcessed.replace(/\{\{speakSpeed\}\}/g, String(options.speakSpeed))
  }

  if (ruleUrlProcessed.includes('{{') && ruleUrlProcessed.includes('}}')) {
    const templateRegex = /\{\{([\s\S]*?)\}\}/g
    let templateMatch: RegExpExecArray | null
    const runtime = getJsRuntime()

    while ((templateMatch = templateRegex.exec(ruleUrlProcessed)) !== null) {
      const jsCode = templateMatch[1]
      if (!jsCode || !jsCode.trim()) continue
      if (runtime) {
        try {
          const r = await runtime.execute(jsCode.trim(), {
            result: ruleUrlProcessed,
            baseUrl,
            source: options.source || {},
            book: options.book || {},
            page: options.page || 1,
            key: options.key || '',
          })
          const replacement = formatJsValue(r)
          ruleUrlProcessed = ruleUrlProcessed.substring(0, templateMatch.index) + replacement + ruleUrlProcessed.substring(templateMatch.index + templateMatch[0].length)
          templateRegex.lastIndex = templateMatch.index + replacement.length
        } catch {
          ruleUrlProcessed = ruleUrlProcessed.substring(0, templateMatch.index) + ruleUrlProcessed.substring(templateMatch.index + templateMatch[0].length)
          templateRegex.lastIndex = templateMatch.index
        }
      }
    }
  }

  if (options.page !== undefined && options.page > 0) {
    PAGE_PATTERN.lastIndex = 0
    ruleUrlProcessed = ruleUrlProcessed.replace(PAGE_PATTERN, (_m, pagesStr: string) => {
      const pages = pagesStr.split(',').map((s: string) => s.trim())
      const idx = options.page! - 1
      const page = pages[idx]
      return page !== undefined ? page : (pages[pages.length - 1] || '')
    })
  }

  let urlNoOption = ruleUrlProcessed
  let urlOption: UrlOption | null = null
  PARAM_PATTERN.lastIndex = 0
  const paramMatch = PARAM_PATTERN.exec(ruleUrlProcessed)
  if (paramMatch) {
    urlNoOption = ruleUrlProcessed.substring(0, paramMatch.index)
    urlOption = parseUrlOption(ruleUrlProcessed.substring(paramMatch.index + 1))
  }

  const isData = /^data:/i.test(urlNoOption.trim())
  let url: string
  if (isData) {
    url = urlNoOption.trim()
  } else {
    url = resolveUrl(urlNoOption, baseUrl)
    const newBase = getBaseUrl(url)
    if (newBase) baseUrl = newBase
    url = encodeQueryNonAscii(url)
  }

  const method: 'GET' | 'POST' = urlOption?.method?.toUpperCase() === 'POST' ? 'POST' : 'GET'
  let body: string | null = null
  if (urlOption?.body !== undefined && urlOption.body !== null) {
    body = typeof urlOption.body === 'string' ? urlOption.body : JSON.stringify(urlOption.body)
  }
  if (urlOption?.headers) {
    for (const [k, v] of Object.entries(urlOption.headers)) {
      headerMap[k] = String(v)
    }
  }
  const charset = urlOption?.charset || null
  const retry = urlOption?.retry || 0
  const useWebView = urlOption?.webView !== undefined &&
    urlOption.webView !== null &&
    urlOption.webView !== '' &&
    urlOption.webView !== false &&
    urlOption.webView !== 'false'
  const webJs = urlOption?.webJs || null
  const bodyJs = urlOption?.bodyJs || null
  const serverID = urlOption?.serverID || null
  const webViewDelayTime = Math.max(0, urlOption?.webViewDelayTime || 0)

  if (urlOption?.js && !isData) {
    const runtime = getJsRuntime()
    if (runtime) {
      try {
        const r = await runtime.execute(urlOption.js, {
          result: url,
          baseUrl,
          source: options.source || {},
          book: options.book || {},
          page: options.page || 1,
          key: options.key || '',
        })
        const formatted = formatJsValue(r)
        if (formatted.trim()) {
          url = formatted.trim()
        }
      } catch {
        // ignore
      }
    }
  }

  return {
    url,
    method,
    headers: headerMap,
    body,
    charset,
    retry,
    useWebView,
    webJs,
    serverID,
    baseUrl,
    bodyJs,
    webViewDelayTime,
  }
}
