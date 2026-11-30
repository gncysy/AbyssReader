// ============================================
// URL 工具 — 移植 Legado NetworkUtils.getAbsoluteURL
// 对齐 io.legado.app.utils.NetworkUtils
// ============================================

/**
 * 是否绝对 URL（以 http:// 或 https:// 开头）。
 * 对齐 Legado StringUtils.isAbsUrl()。
 */
export function isAbsUrl(url: string): boolean {
  if (!url) return false
  const lower = url.toLowerCase()
  return lower.startsWith('http://') || lower.startsWith('https://')
}

/**
 * 是否 data URL（以 data: 开头）。
 * 对齐 Legado StringUtils.isDataUrl()。
 */
export function isDataUrl(url: string): boolean {
  if (!url) return false
  return url.toLowerCase().startsWith('data:')
}

/**
 * 去掉 URL 的 `,{...}` 尾缀，只保留纯 URL 部分。
 * 用于解析 baseURL（Legado: baseURL.substringBefore(",")）。
 */
export function stripUrlOptions(url: string): string {
  if (!url) return url
  const idx = url.indexOf(',{')
  return idx === -1 ? url : url.substring(0, idx)
}

/**
 * 解析 URL 的 `,{...}` 尾缀为对象。
 * 返回 { url: 纯 URL, options: 解析后的对象或 null }。
 */
export function parseUrlOptions(url: string): { url: string; options: Record<string, unknown> | null } {
  if (!url) return { url, options: null }
  const idx = url.indexOf(',{')
  if (idx === -1) return { url, options: null }
  const cleanUrl = url.substring(0, idx)
  const optionStr = url.substring(idx + 1)
  try {
    const parsed = JSON.parse(optionStr)
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      return { url: cleanUrl, options: parsed as Record<string, unknown> }
    }
  } catch {
    // 尾缀不是合法 JSON，保留原串
  }
  return { url, options: null }
}

/**
 * 检查 URL 是否含非法字符（中文、空格、控制字符等）。
 * 对齐 Java java.net.URL 对非法字符抛 MalformedURLException 的行为。
 *
 * JS 的 new URL 会对非 ASCII 做 IDNA 编码/百分号编码，
 * 不抛异常，导致 `https://a.com已整理` 被编码成
 * `https://a.xn--com...` 这种错误域名。Java 会抛异常。
 * 这里模拟 Java 行为：含非法字符时返回 false，调用方回退原串。
 */
function hasIllegalChars(url: string): boolean {
  if (!url) return false
  // 提取 host 部分（scheme:// 到第一个 / ? # 之前）
  const m = /^[a-z][a-z0-9+.-]*:\/\/([^/?#]*)/i.exec(url)
  if (!m) return false
  const hostPort = m[1] || ''
  // host 含非 ASCII（中文、emoji 等）→ 非法
  // eslint-disable-next-line no-control-regex
  if (/[^\x00-\x7F]/.test(hostPort)) return true
  // host 含空格或控制字符 → 非法
  // eslint-disable-next-line no-control-regex
  if (/[\s\x00-\x1F\x7F]/.test(hostPort)) return true
  // host 里出现 `&` `=` 等查询参数符号（说明中文残留）→ 非法
  if (/[&=]/.test(hostPort)) return true
  return false
}

/**
 * 获取绝对地址。
 * 对齐 Legado NetworkUtils.getAbsoluteURL(baseURL: URL?, relativePath: String)。
 *
 * 规则（严格对齐 Legado）：
 * 1. relativePath.trim()
 * 2. baseURL == null → 返回 trim 后的 relativePath
 * 3. relativePath 是绝对 URL（http/https）→ 原样返回（含 ,{...} 尾缀）
 * 4. relativePath 是 data: → 原样返回
 * 5. relativePath 以 javascript 开头 → 返回 ''
 * 6. relativePath 的 host 含非法字符（中文/空格等）→ 返回原串（模拟 Java 抛异常）
 * 7. 否则 new URL(relativePath, baseURL) 标准解析
 * 8. 解析失败 → 返回 trim 后的 relativePath
 */
export function getAbsoluteURL(baseURL: string | null | undefined, relativePath: string): string {
  const relativePathTrim = (relativePath || '').trim()
  if (!baseURL) return relativePathTrim

  // 解析 baseURL 时去掉 ,{...} 尾缀（Legado: baseURL.substringBefore(",")）
  const cleanBase = stripUrlOptions(baseURL)
  let baseUrlObj: URL | null = null
  try {
    baseUrlObj = new URL(cleanBase)
  } catch {
    baseUrlObj = null
  }
  if (!baseUrlObj) return relativePathTrim

  if (isAbsUrl(relativePathTrim)) {
    // 绝对 URL 也要检查 host 非法性（对齐 Java：`new URL("https://a.com已整理")` 抛异常）
    if (hasIllegalChars(relativePathTrim)) return relativePathTrim
    return relativePathTrim
  }
  if (isDataUrl(relativePathTrim)) return relativePathTrim
  if (relativePathTrim.toLowerCase().startsWith('javascript')) return ''

  // 相对路径拼成绝对后检查 host 非法性
  // 例：base=https://a.com/，relative=`已整理&chapter_id=1` →
  //     new URL 得到 https://a.com/已整理&chapter_id=1（path 含中文，合法）
  // 但若 relative 以 `//` 开头或含完整 host 且 host 非法，则拒绝
  if (/^\/\//.test(relativePathTrim) || /^[a-z][a-z0-9+.-]*:\/\//i.test(relativePathTrim)) {
    const absoluteCandidate = /^\/\//.test(relativePathTrim)
      ? `${baseUrlObj.protocol}${relativePathTrim}`
      : relativePathTrim
    if (hasIllegalChars(absoluteCandidate)) return relativePathTrim
  }

  try {
    return new URL(relativePathTrim, baseUrlObj).toString()
  } catch {
    return relativePathTrim
  }
}
