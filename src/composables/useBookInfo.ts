// ============================================
// useBookInfo — 书籍详情加载 & 缓存（完整对齐 Legado BookInfo.kt）
// ============================================

import { reactive, ref } from 'vue'
import { getString, getStringList, getElements } from '@engine/parser/index.js'
import { fetchWithWebviewFallback } from '@/services/fetch.js'
import { formatWordCount } from '@engine/business/search/parser.js'
import { logError, logInfo } from '@engine/log/index.js'
import type { Book, BookSource } from '@/types'
import type { EngineBookSource, ParseContext } from '@engine/types.js'

const CACHE_TTL = 30 * 60 * 1000 // 30 分钟
const INTRO_HTML_PREFIXES = ['<usehtml>', '<md>', '<useweb>'] as const

interface BookInfoCache {
  intro: string | null
  kind: string | null
  lastChapter: string | null
  wordCount: string | null
  tocUrl: string | null
  tocHtml: string | null
  coverUrl: string | null
  timestamp: number
}

const globalBookInfoCache = reactive(new Map<string, BookInfoCache>())

function toEngineBookSource(source: BookSource): EngineBookSource {
  return source as unknown as EngineBookSource
}

function hasHtmlPrefix(str: string): boolean {
  const trimmed = str.trimStart()
  return INTRO_HTML_PREFIXES.some((p) => trimmed.startsWith(p))
}

function isHtmlContent(str: string): boolean {
  if (hasHtmlPrefix(str)) return false
  return str.startsWith('<') && str.includes('>') && str.length > 100
}

function safeString(val: unknown): string | null {
  if (val === null || val === undefined) return null
  if (typeof val === 'string') {
    if (val.length === 0) return null
    if (isHtmlContent(val)) return null
    return val
  }
  if (typeof val === 'number') return String(val)
  if (typeof val === 'object' && val !== null) {
    const obj = val as Record<string, unknown>
    if (typeof obj.src === 'string') return obj.src
    if (typeof obj.href === 'string') return obj.href
    if (typeof obj.getAttribute === 'function') {
      const getAttr = obj.getAttribute as (name: string) => string | null
      const src = getAttr('src')
      if (src) return src
      const href = getAttr('href')
      if (href) return href
    }
  }
  return null
}

function safeIntro(val: unknown): string | null {
  if (val === null || val === undefined) return null
  if (typeof val !== 'string' || val.length === 0) return null
  if (hasHtmlPrefix(val)) return val.trimStart()
  if (isHtmlContent(val)) return null
  return val
}

interface RuleBookInfoLike {
  init?: string | null
  canReName?: string | null
  intro?: string | null
  kind?: string | null
  lastChapter?: string | null
  coverUrl?: string | null
  tocUrl?: string | null
  wordCount?: string | null
  name?: string | null
  author?: string | null
  [key: string]: unknown
}

function isRuleBookInfo(value: unknown): value is RuleBookInfoLike {
  return value !== null && typeof value === 'object'
}

export function useBookInfo() {
  const loadedIntro = ref<string | null>(null)
  const loadedKind = ref<string | null>(null)
  const loadedLastChapter = ref<string | null>(null)
  const loadedWordCount = ref<string | null>(null)
  const loadedTocUrl = ref<string | null>(null)
  const loadedTocHtml = ref<string | null>(null)
  const loadedCover = ref<string | null>(null)

  async function loadBookInfo(book: Book, source: BookSource): Promise<void> {
    if (!book || !source) return
    logInfo('bookshelf', 'frontend', `[详情] loadBookInfo 开始 bookUrl="${book.bookUrl}" bookSourceUrl="${source.bookSourceUrl}" name="${book.name}"`)
    const cacheKey = book.bookUrl
    const cached = globalBookInfoCache.get(cacheKey)
    if (cached && Date.now() - cached.timestamp < CACHE_TTL) {
      loadedIntro.value = cached.intro
      loadedKind.value = cached.kind
      loadedLastChapter.value = cached.lastChapter
      loadedWordCount.value = cached.wordCount
      loadedTocUrl.value = cached.tocUrl
      loadedTocHtml.value = cached.tocHtml
      if (cached.coverUrl) {
        loadedCover.value = cached.coverUrl
        if (!book.coverUrl) {
          book.coverUrl = cached.coverUrl
        }
      } else {
        loadedCover.value = book.customCoverUrl || book.coverUrl || null
      }
      if (cached.tocUrl) book.tocUrl = cached.tocUrl
      logInfo('bookshelf', 'frontend', `[详情] 命中缓存 tocUrl="${cached.tocUrl}"`)
      return
    }

    try {
      const html = await fetchWithWebviewFallback(book.bookUrl, {
        source,
        timeout: 30000,
      })

      logInfo('bookshelf', 'frontend', `[详情] fetch 完成 html长度=${html ? html.length : 0} bookUrl="${book.bookUrl}"`)

      if (!html) return

      const ruleRaw = source.ruleBookInfo
      if (!isRuleBookInfo(ruleRaw)) return

      const engineSource = toEngineBookSource(source)
      const baseCtx: ParseContext = { source: engineSource, baseUrl: book.bookUrl, result: html }

      logInfo('bookshelf', 'frontend', `[详情] 解析 ctx.baseUrl="${baseCtx.baseUrl}"`)

      // 对齐 Legado BookInfo.kt L60-65：执行 infoRule.init
      let workingContent: unknown = html
      if (ruleRaw.init && ruleRaw.init.trim()) {
        try {
          const initElements = await getElements(html, ruleRaw.init, baseCtx)
          if (Array.isArray(initElements) && initElements.length > 0) {
            workingContent = initElements[0]
          }
        } catch {
          workingContent = html
        }
      }

      const ctx: ParseContext = { ...baseCtx, result: workingContent }

      // 对齐 Legado BookInfo.kt L66-81：name / author 可被详情页覆盖
      const canReName = typeof ruleRaw.canReName === 'string' && ruleRaw.canReName.trim() !== ''
      if (ruleRaw.name) {
        const nameStr = safeString(await getString(workingContent, ruleRaw.name, ctx))
        if (nameStr && (canReName || !book.name)) {
          book.name = nameStr
        }
        logInfo('bookshelf', 'frontend', `[详情] name="${nameStr ?? ''}"`)
      }
      if (ruleRaw.author) {
        const authorStr = safeString(await getString(workingContent, ruleRaw.author, ctx))
        if (authorStr && (canReName || !book.author)) {
          book.author = authorStr
        }
      }

      // 对齐 Legado BookInfo.kt L86：kind 用 getStringList
      if (ruleRaw.kind) {
        try {
          const kindList = await getStringList(workingContent, ruleRaw.kind, ctx)
          if (Array.isArray(kindList) && kindList.length > 0) {
            const joined = kindList.filter(Boolean).join(',')
            if (joined) {
              loadedKind.value = joined
              book.kind = joined
            }
          }
        } catch {
          // ignore
        }
      }
      // 对齐 Legado BookInfo.kt L100：wordCount 走 wordCountFormat
      if (ruleRaw.wordCount) {
        const raw = await getString(workingContent, ruleRaw.wordCount, ctx)
        const rawStr = safeString(raw)
        if (rawStr) {
          loadedWordCount.value = formatWordCount(rawStr) || rawStr
        }
      }
      if (ruleRaw.lastChapter) {
        loadedLastChapter.value = safeString(await getString(workingContent, ruleRaw.lastChapter, ctx))
      }

      // 对齐 Legado BookInfo.kt L118-127：intro 保留 <usehtml>/<md>/<useweb> 前缀
      if (ruleRaw.intro) {
        const rawIntro = await getString(workingContent, ruleRaw.intro, ctx)
        const introStr = safeIntro(rawIntro)
        if (introStr) {
          loadedIntro.value = introStr
          book.intro = introStr
        }
      }

      if (ruleRaw.coverUrl) {
        const rawCover = await getString(workingContent, ruleRaw.coverUrl, ctx)
        const coverStr = safeString(rawCover)
        if (coverStr) {
          try {
            const resolved = coverStr.startsWith('http') ? coverStr : new URL(coverStr, book.bookUrl).href
            loadedCover.value = resolved
            book.coverUrl = resolved
          } catch {
            loadedCover.value = coverStr
            book.coverUrl = coverStr
          }
        }
      }

      // 对齐 Legado BookInfo.kt L152-158：
      //   book.tocUrl = getString(infoRule.tocUrl, isUrl = true)
      //   if (book.tocUrl.isEmpty()) book.tocUrl = baseUrl
      //   if (book.tocUrl == baseUrl) book.tocHtml = body
      let tocUrl: string | null = null
      if (ruleRaw.tocUrl && ruleRaw.tocUrl !== '{{baseUrl}}') {
        logInfo('bookshelf', 'frontend', `[详情] 开始解析 tocUrl 规则 baseUrl="${ctx.baseUrl}"`)
        const raw = await getString(workingContent, ruleRaw.tocUrl, { ...ctx, isUrl: true })
        tocUrl = safeString(raw)
        logInfo('bookshelf', 'frontend', `[详情] tocUrl 解析结果="${tocUrl ?? ''}"`)
      }
      if (!tocUrl) tocUrl = book.bookUrl
      loadedTocUrl.value = tocUrl
      if (tocUrl === book.bookUrl) {
        loadedTocHtml.value = html
        book.tocHtml = html
      } else {
        loadedTocHtml.value = null
      }
      // 对齐 Legado：book.tocUrl 写回，供持久化 / 缓存键使用
      book.tocUrl = tocUrl

      if (!loadedCover.value) {
        loadedCover.value = book.customCoverUrl || book.coverUrl || null
      }

      globalBookInfoCache.set(cacheKey, {
        intro: loadedIntro.value,
        kind: loadedKind.value,
        lastChapter: loadedLastChapter.value,
        wordCount: loadedWordCount.value,
        tocUrl: loadedTocUrl.value,
        tocHtml: loadedTocHtml.value,
        coverUrl: loadedCover.value,
        timestamp: Date.now(),
      })
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err)
      logError('bookshelf', 'frontend', `[详情] 加载失败: ${msg}`)
    }
  }

  return { loadedIntro, loadedKind, loadedLastChapter, loadedWordCount, loadedTocUrl, loadedTocHtml, loadedCover, loadBookInfo }
}
