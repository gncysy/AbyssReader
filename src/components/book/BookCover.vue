<template>
  <div class="book-cover" @mouseenter="hovered = true" @mouseleave="hovered = false">
    <div class="cover-placeholder">
      <div class="cover-overlay">
        <div class="cover-title">{{ title || '未命名' }}</div>
        <div class="cover-author">{{ author || '佚名' }}</div>
      </div>
    </div>
    <img
      v-if="displaySrc && !failed"
      :src="displaySrc"
      loading="lazy"
      class="cover-img"
      :class="{ 'cover-img-loaded': loaded }"
      @load="onLoadSuccess"
      @error="onLoadError"
    />
    <div v-if="hovered && !disableChange" class="cover-hover-overlay" @click.stop="$emit('change-cover')">
      <span class="cover-hover-text">更换封面</span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { proxyCover } from '@/services/comic.js'

const props = withDefaults(defineProps<{
  /** 封面 URL，可含 Legado 的 ,{...} 尾缀 */
  src: string | null
  title: string
  author: string
  disableChange?: boolean
  /** 书源 URL（book.origin），用于代理时精确匹配书源 header */
  origin?: string | null
  /** 代理失败后的备选直连 URL（Legado 无此机制，保留兼容旧调用） */
  fallbackUrls?: string[]
}>(), {
  disableChange: false,
  origin: null,
  fallbackUrls: () => [],
})

const emit = defineEmits<{ 'load-error': []; 'change-cover': [] }>()

const failed = ref(false)
const loaded = ref(false)
const hovered = ref(false)
const proxiedSrc = ref<string | null>(null)
const proxyAttempted = ref(false)
const fallbackIndex = ref(0)

/**
 * 拆出纯 URL 部分（供 <img> 直连）和 options（供代理）。
 * 对齐 Legado：,{...} 尾缀由请求层解析为 headers，不在显示层剥离。
 */
function parseUrl(raw: string): { cleanUrl: string; raw: string } {
  if (!raw) return { cleanUrl: '', raw: '' }
  const idx = raw.indexOf(',{')
  if (idx === -1) return { cleanUrl: raw, raw }
  return { cleanUrl: raw.substring(0, idx), raw }
}

const primary = computed(() => parseUrl(props.src || ''))

const displaySrc = computed(() => {
  if (proxiedSrc.value) return proxiedSrc.value
  if (fallbackIndex.value > 0) {
    const fb = props.fallbackUrls[fallbackIndex.value - 1]
    return fb ? parseUrl(fb).cleanUrl : null
  }
  return primary.value.cleanUrl || null
})

function resetState(): void {
  failed.value = false
  loaded.value = false
  proxiedSrc.value = null
  proxyAttempted.value = false
  fallbackIndex.value = 0
}

watch(() => [props.src, props.origin, props.fallbackUrls], resetState)

function onLoadSuccess(): void {
  failed.value = false
  loaded.value = true
}

async function onLoadError(): Promise<void> {
  // 当前显示代理结果 → 代理也失败，彻底失败（不再切 fallback，避免无限循环）
  if (proxiedSrc.value) {
    loaded.value = false
    failed.value = true
    emit('load-error')
    return
  }

  // 当前是 fallback URL 且还有下一个 → 切下一个
  if (fallbackIndex.value > 0) {
    if (fallbackIndex.value < props.fallbackUrls.length) {
      loaded.value = false
      fallbackIndex.value++
      return
    }
    // fallback 用完，彻底失败
    loaded.value = false
    failed.value = true
    emit('load-error')
    return
  }

  // 主 URL 直连失败 → 走代理一次（对齐 Legado 带书源 header 请求）
  if (primary.value.raw && !proxyAttempted.value) {
    proxyAttempted.value = true
    try {
      const source = {
        bookSourceUrl: props.origin || '',
        bookSourceName: '',
      }
      const dataUrl = await proxyCover(primary.value.raw, JSON.stringify(source))
      if (dataUrl && dataUrl.startsWith('data:')) {
        proxiedSrc.value = dataUrl
        loaded.value = false
        failed.value = false
        return
      }
    } catch {
      // ignore
    }
  }

  // 代理失败 → 切 fallback（如果有）
  if (props.fallbackUrls.length > 0) {
    loaded.value = false
    fallbackIndex.value = 1
    return
  }

  // 无 fallback → 彻底失败
  loaded.value = false
  failed.value = true
  emit('load-error')
}
</script>

<style scoped>
.book-cover {
  width: 100%;
  height: 100%;
  background: var(--bg-hover);
  overflow: hidden;
  position: relative;
  border-radius: inherit;
}

.cover-img {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
  opacity: 0;
  transition: opacity 0.25s ease;
  z-index: 1;
}

.cover-img-loaded {
  opacity: 1;
}

.cover-placeholder {
  position: absolute;
  inset: 0;
  background: url('/images/cover.jpg') center/cover;
  z-index: 0;
}

.cover-overlay {
  position: absolute;
  inset: 0;
  background: rgba(0, 0, 0, 0.5);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: flex-end;
  padding: 18px;
  text-align: center;
}

.cover-title {
  font-size: 16px;
  font-weight: 600;
  color: #fff;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.cover-author {
  font-size: 12px;
  color: rgba(255, 255, 255, 1);
  margin-top: 4px;
}

.cover-hover-overlay {
  position: absolute;
  inset: 0;
  z-index: 10;
  border-radius: inherit;
  background: rgba(0, 0, 0, 0.45);
  backdrop-filter: blur(6px);
  -webkit-backdrop-filter: blur(6px);
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.3s ease;
}

.book-cover:hover .cover-hover-overlay {
  opacity: 1;
}

.cover-hover-text {
  color: #fff;
  font-size: 18px;
  font-weight: 400;
  letter-spacing: 0.1em;
  user-select: none;
}
</style>
