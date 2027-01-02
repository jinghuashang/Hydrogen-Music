<script setup>
  import { ref, computed, onMounted } from 'vue'
  import { marked } from 'marked'
  import DOMPurify from 'dompurify'
  import { useOtherStore } from '../store/otherStore';

  const otherStore = useOtherStore()
  const isActive = ref(false)

  const isAutoDownloading = computed(() => otherStore.autoUpdateStatus === 'downloading')
  const isReady = computed(() => otherStore.autoUpdateStatus === 'ready')
  const isInstalling = computed(() => otherStore.autoUpdateStatus === 'installing')
  const isFailed = computed(() => otherStore.autoUpdateStatus === 'failed')
  const autoProgress = computed(() => otherStore.autoUpdateProgress)
  const totalSize = computed(() => otherStore.autoUpdateTotalSize)
  const downloadedSize = computed(() => otherStore.autoUpdateDownloadedSize)

  const isPortable = computed(() => otherStore.updateAction === 'portable')
  const isRustPage = computed(() => otherStore.isRustUpdate && otherStore.updateAction === 'page')
  const buttonText = computed(() => {
    if (isRustPage.value) return '查看发布页'
    if (isAutoDownloading.value) return '下载中...'
    if (isInstalling.value) return isPortable.value ? '打开中...' : '安装中...'
    if (isReady.value) return isPortable.value ? '打开目录' : '安装'
    if (isFailed.value) return '重试'
    return isPortable.value ? '下载独立版' : '更新'
  })

  const formattedReleaseBody = computed(() => {
    if (!otherStore.releaseBody) return '暂无更新说明'
    const filtered = otherStore.releaseBody
      .split('\n')
      .filter(line => !/full\s*changelog/i.test(line.trim()))
      .join('\n')
    // releaseBody 来自可能被镜像篡改的远端 JSON，渲染前必须消毒
    return DOMPurify.sanitize(marked.parse(filtered), {
      USE_PROFILES: { html: true },
      // 禁止文档级样式/表单等主动内容，只保留展示型标签
      FORBID_TAGS: ['style', 'form', 'input', 'button', 'textarea', 'select', 'template', 'iframe', 'object', 'embed'],
      FORBID_ATTR: ['style'],
    })
  })

  onMounted(() => {
    setTimeout(() => {
      isActive.value = true
    }, 150)
  })
  const close = () => {
    if (isInstalling.value) return
    // 下载中允许"忽略"：取消后台下载，避免用户没有任何取消途径
    if (isAutoDownloading.value) {
      if (typeof windowApi.cancelAutoDownloadUpdate === 'function') windowApi.cancelAutoDownloadUpdate()
    }
    isActive.value = false
    setTimeout(() => {
      otherStore.toUpdate = false
      otherStore.updateAction = ''
      otherStore.isRustUpdate = false
      otherStore.releaseBody = ''
      otherStore.autoUpdateStatus = null
      otherStore.autoUpdateProgress = 0
      otherStore.autoUpdateError = null
    }, 400)
  }
  const openReleasePage = async () => {
    const opened = await windowApi.openUpdateDownload?.().catch(() => false)
    if (!opened) windowApi.toRegister('https://github.com/jinghuashang/Hydrogen-Music/releases')
  }
  const toUpdate = async () => {
    // 已下载完成：用户确认后才启动安装程序
    if (otherStore.autoUpdateStatus === 'ready') {
      otherStore.autoUpdateStatus = 'installing'
      try {
        const r = await windowApi.installUpdate()
        if (r === 'shown') {
          otherStore.autoUpdateStatus = null
          close()
        } else if (r !== 'started') {
          otherStore.autoUpdateStatus = 'failed'
          otherStore.autoUpdateError = isPortable.value ? '无法打开下载目录' : '安装程序启动失败'
        }
      } catch (e) {
        otherStore.autoUpdateStatus = 'failed'
        otherStore.autoUpdateError = isPortable.value ? '无法打开下载目录' : '安装程序启动失败'
      }
      return
    }
    if (isPortable.value || otherStore.updateAction === 'install') {
      otherStore.autoUpdateStatus = 'downloading'
      otherStore.autoUpdateProgress = 0
      try {
        const r = await windowApi.startUpdateDownload()
        if (r === 'ready') {
          // 已下载完成（安装失败后重试）：直接回到可安装状态
          otherStore.autoUpdateStatus = 'ready'
        } else if (r !== 'started') {
          otherStore.autoUpdateStatus = 'failed'
          otherStore.autoUpdateError = r === 'not-ready' ? '请重新检查更新' : '下载启动失败'
        }
      } catch (e) {
        otherStore.autoUpdateStatus = 'failed'
        otherStore.autoUpdateError = '下载启动失败'
      }
    } else {
      await openReleasePage()
      close()
    }
  }
  // 更新说明中的链接一律交给系统浏览器打开，避免特权窗口导航
  const onReleaseClick = (e) => {
    const a = e.target?.closest?.('a')
    if (!a) return
    e.preventDefault()
    const href = a.getAttribute('href') || ''
    if (/^https?:\/\//i.test(href)) windowApi.toRegister(href)
  }
</script>

<template>
  <div class="update-mask"></div>
  <div class="update-container" :class="{'update-container-active': isActive}">
    <div class="update-dialog">
      <div class="update-header">
        <div class="update-icon">
          <svg viewBox="0 0 1024 1024" version="1.1" xmlns="http://www.w3.org/2000/svg" width="32" height="32">
            <path d="M512 64C264.6 64 64 264.6 64 512s200.6 448 448 448 448-200.6 448-448S759.4 64 512 64z m0 820c-205.4 0-372-166.6-372-372s166.6-372 372-372 372 166.6 372 372-166.6 372-372 372z" fill="rgba(255,255,255,0.6)"/>
            <path d="M512 304c-13.2 0-24 10.8-24 24v352c0 13.2 10.8 24 24 24s24-10.8 24-24V328c0-13.2-10.8-24-24-24z" fill="rgba(255,255,255,0.6)"/>
            <path d="M512 720c-13.2 0-24 10.8-24 24v48c0 13.2 10.8 24 24 24s24-10.8 24-24v-48c0-13.2-10.8-24-24-24z" fill="rgba(255,255,255,0.6)"/>
          </svg>
        </div>
        <span class="update-title">发现新版本</span>
      </div>
      <div class="update-body">
        <div class="version-info">
          <span class="version-label">最新版本</span>
          <span class="version-number">{{ otherStore.newVersion }}</span>
        </div>
        <div class="release-body">
          <div class="release-label">
            更新内容
            <button v-if="isPortable" type="button" @click="openReleasePage">查看发布页</button>
          </div>
          <div class="release-content" v-html="formattedReleaseBody" @click="onReleaseClick"></div>
        </div>
        <div class="download-section" v-if="isAutoDownloading || isReady || isInstalling || isFailed">
          <div class="progress-bar">
            <div class="progress-fill" :style="{width: autoProgress + '%'}"></div>
          </div>
          <div class="progress-info" v-if="isAutoDownloading">
            <span class="progress-text">下载中 {{ autoProgress }}%</span>
            <span class="progress-size" v-if="totalSize">{{ downloadedSize }} / {{ totalSize }}</span>
          </div>
          <span class="progress-text" v-else-if="isReady">{{ isPortable ? '已校验，请从下载目录手动启动独立版' : '下载完成，点击「安装」继续' }}</span>
          <span class="progress-text" v-else-if="isInstalling">{{ isPortable ? '正在打开下载目录...' : '正在启动安装程序...' }}</span>
          <span class="progress-text error" v-else-if="isFailed">{{ otherStore.autoUpdateError || '更新失败' }}</span>
        </div>
        <div class="download-section" v-else-if="isPortable">
          <span class="progress-text">Rust 独立版不会覆盖当前客户端，首次使用需重新登录。</span>
        </div>
        <div class="download-section" v-else-if="isRustPage">
          <span class="progress-text">未找到当前平台可校验的 Rust 独立版，请在发布页选择安装包。</span>
        </div>
      </div>
      <div class="update-actions">
        <div class="btn btn-ignore" :class="{'btn-disabled': isInstalling}" @click="close()">
          {{ isFailed ? '关闭' : '忽略' }}
        </div>
        <div class="btn btn-update" :class="{'btn-downloading': isAutoDownloading || isInstalling}" @click="!isAutoDownloading && !isInstalling && toUpdate()">
          {{ buttonText }}
        </div>
      </div>
    </div>
    <span class="corner corner-tl"></span>
    <span class="corner corner-tr"></span>
    <span class="corner corner-bl"></span>
    <span class="corner corner-br"></span>
  </div>
</template>

<style scoped lang="scss">
  .update-mask {
    width: 100%;
    height: 100%;
    position: fixed;
    top: 0;
    left: 0;
    background-color: rgba(0, 0, 0, 0.15);
    z-index: 999;
  }
  .update-container {
    z-index: 1000;
    width: 0;
    height: 0;
    background-image: url('../assets/img/halftone.png');
    background-size: 40%;
    background-repeat: repeat;
    background-color: rgb(14, 14, 14);
    position: fixed;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    overflow: hidden;

    &-active {
      width: 420px;
      height: 320px;
      padding: 20px 24px;
    }
    .update-dialog {
      width: 100%;
      height: 100%;
      display: flex;
      flex-direction: column;
      justify-content: space-between;
      overflow: hidden;
      .update-header {
        display: flex;
        flex-direction: row;
        align-items: center;
        .update-icon {
          margin-right: 8px;
          width: 24px;
          height: 24px;
          display: flex;
          align-items: center;
          justify-content: center;
          svg {
            width: 100%;
            height: 100%;
          }
        }
        .update-title {
          font: 16px SourceHanSansCN-Bold;
          color: rgba(255, 255, 255, 0.95);
        }
      }
      .update-body {
        flex: 1;
        overflow: hidden;
        display: flex;
        flex-direction: column;
        .version-info {
          display: flex;
          flex-direction: row;
          align-items: center;
          margin-bottom: 12px;
          .version-label {
            font: 13px SourceHanSansCN-Bold;
            color: rgba(255, 255, 255, 0.6);
            margin-right: 10px;
          }
          .version-number {
            font: 22px Bender-Bold;
            color: rgba(255, 255, 255, 0.95);
          }
        }
        .release-body {
          display: flex;
          flex-direction: column;
          flex: 1;
          min-height: 0;
          margin-bottom: 12px;
          text-align: left;
          .release-label {
            display: flex;
            align-items: center;
            justify-content: space-between;
            font: 12px SourceHanSansCN-Bold;
            color: rgba(255, 255, 255, 0.5);
            margin-bottom: 6px;
            button {
              background: none;
              padding: 0;
              border: 0;
              font: inherit;
              color: rgba(180, 210, 230, 0.9);
              cursor: pointer;
              &:hover { text-decoration: underline; }
            }
          }
          .release-content {
            font: 12px SourceHanSansCN-Bold;
            color: rgba(255, 255, 255, 0.85);
            line-height: 1.6;
            overflow-y: auto;
            flex: 1;
            min-height: 0;
            scrollbar-width: none;
            &::-webkit-scrollbar {
              width: 0;
              display: none;
            }
            text-align: left;
            :deep(h2), :deep(h3) {
              font-size: 13px;
              margin: 8px 0 4px;
              font-weight: bold;
              color: rgba(255, 255, 255, 0.98);
            }
            :deep(ul) {
              padding-left: 16px;
              margin: 4px 0;
            }
            :deep(li) {
              margin: 2px 0;
              color: rgba(255, 255, 255, 0.6);
            }
            :deep(p) {
              margin: 4px 0;
              color: rgba(255, 255, 255, 0.6);
            }
            :deep(a) {
              color: rgba(180, 210, 230, 0.7);
            }
          }
        }
        .download-section {
          margin-bottom: 12px;
          .progress-bar {
            width: 100%;
            height: 4px;
            background-color: rgba(255, 255, 255, 0.15);
            overflow: hidden;
            .progress-fill {
              height: 100%;
              background-color: rgba(255, 255, 255, 0.8);
              transition: width 0.2s;
            }
          }
          .progress-info {
            display: flex;
            justify-content: space-between;
            margin-top: 4px;
            .progress-text {
              font: 11px SourceHanSansCN-Bold;
              color: rgba(255, 255, 255, 0.6);
            }
            .progress-size {
              font: 11px SourceHanSansCN-Bold;
              color: rgba(255, 255, 255, 0.4);
            }
          }
          .progress-text {
            display: block;
            margin-top: 4px;
            font: 11px SourceHanSansCN-Bold;
            color: rgba(255, 255, 255, 0.6);
            text-align: right;
          }
          .progress-text.error {
            color: #ff6b6b;
          }
        }
      }
      .update-actions {
        display: flex;
        flex-direction: row;
        align-items: center;
        justify-content: flex-end;
        .btn {
          padding: 8px 20px;
          font: 14px SourceHanSansCN-Bold;
          color: rgba(255, 255, 255, 0.9);
          border: 0.5px solid rgba(255, 255, 255, 0.6);
          transition: 0.2s;
          &:hover {
            cursor: pointer;
            background-color: rgba(255, 255, 255, 0.9);
            color: black;
          }
        }
        .btn-ignore {
          margin-right: 16px;
        }
        .btn-downloading {
          opacity: 0.6;
          &:hover {
            cursor: not-allowed;
            background-color: transparent;
            color: rgba(255, 255, 255, 0.9);
          }
        }
        .btn-disabled {
          opacity: 0.6;
          &:hover {
            cursor: not-allowed;
            background-color: transparent;
            color: rgba(255, 255, 255, 0.9);
          }
        }
      }
    }
    .corner {
      width: 9px;
      height: 9px;
      background-color: rgb(247, 247, 247);
      position: absolute;
      opacity: 0;
      animation: corner-blink 0.4s forwards;
    }
    .corner-tl { top: -4px; left: -4px; }
    .corner-tr { top: -4px; right: -4px; }
    .corner-bl { bottom: -4px; left: -4px; }
    .corner-br { bottom: -4px; right: -4px; }
  }

  @keyframes corner-blink {
    0%  { opacity: 0; }
    10% { opacity: 1; }
    20% { opacity: 0; }
    30% { opacity: 1; }
    40% { opacity: 0; }
    50% { opacity: 1; }
    60% { opacity: 0; }
    70% { opacity: 1; }
    80% { opacity: 0; }
    90% { opacity: 0; }
    100%{ opacity: 1; }
  }
</style>

<style lang="scss">
  .update-container {
    animation: update-dialog-in 0.4s 0.15s forwards;
  }
  @keyframes update-dialog-in {
    0%  { width: 0; height: 0; padding: 0; }
    50% { width: 420px; height: 0; padding: 0; }
    100%{ width: 420px; height: 320px; padding: 20px 24px; }
  }
</style>
